//! The store beside a Git that gitregister did not start: the settings that its `config` has for one (REQ-STORE-007, DECISIONS
//! D72, D96 point 10, D102), and what one that was killed leaves.

use std::path::Path;
use std::process::Command;

use register_kernel::sha256::hex_digest;

use super::*;
use crate::disturbed::Lost;

/// The settings, as `git config --file` names and prints them.
const KEYS: [(&str, &str); 6] = [
    ("gc.pruneExpire", "never"),
    ("gc.packRefs", "false"),
    ("gc.bigPackThreshold", "0"),
    ("gc.auto", "0"),
    ("repack.packKeptObjects", "true"),
    ("maintenance.strategy", "gc"),
];

/// Those of the settings that the `config` of the store lacks.
pub fn lacking(store: &str) -> Vec<&'static str> {
    let config = format!("{store}/config");
    let lacks = |(key, value): &(&'static str, &str)| {
        let mut read = Command::new("git");
        read.args(["config", "--file", &config, "--get", key]);
        read.envs([crate::support::ceiling()]);
        let read = read.output().unwrap();
        String::from_utf8_lossy(&read.stdout).trim_end() != *value
    };
    let lacking = KEYS.into_iter().filter(lacks);
    lacking.map(|(key, _)| key).collect()
}

/// Takes a setting out of the `config` of the store.
pub fn take_out(store: &str, key: &str) {
    let config = format!("{store}/config");
    git(store, &["config", "--file", &config, "--unset-all", key]);
}

/// A store as versions before the settings made it.
pub fn take_all_out(store: &str) {
    KEYS.into_iter().for_each(|(key, _)| take_out(store, key));
    assert_eq!(lacking(store).len(), KEYS.len());
}

/// A command that a person types in the store. Git would do its upkeep in the background after some, and the test wants to see it.
fn types(program: &Path, planted: &Planted, own: &str, arguments: &[&str]) {
    let home = planted.fixture.dir.at("person");
    write(&format!("{home}/.gitconfig"), own.as_bytes());
    let mut typed = Command::new(program);
    typed
        .env_clear()
        .envs(crate::support::plain_env(Path::new(&home)));
    typed.args([
        "-c",
        "gc.autoDetach=false",
        "-c",
        "maintenance.autoDetach=false",
    ]);
    // Whether it succeeds is not the question: one that stops at the damaged copy has deleted nothing.
    typed
        .current_dir(&planted.store)
        .args(arguments)
        .output()
        .unwrap();
}

/// So many single objects that Git takes it for time to pack. The names are those of a store with SHA-256.
fn plant_many(store: &str) {
    let texts = (0u64..).map(|number| number.to_string());
    let is_there = |text: &String| {
        let bytes = format!("blob {}\0{text}", text.len());
        hex_digest(bytes.as_bytes()).starts_with("17")
    };
    for text in texts.filter(is_there).take(30) {
        plant::object(store, "blob", text.as_bytes());
    }
}

/// What somebody types in the store.
struct Typed {
    arguments: &'static [&'static str],
    /// Where the damaged copies are. The whole ones are single objects.
    damaged: Second,
    /// What the person has in the configuration of the home directory.
    own: &'static str,
    /// The setting without which this deletes the whole copies, if there is one.
    key: Option<&'static str>,
    /// Whether an older Git needs that setting too.
    is_of_every_git: bool,
}

const TYPED: [Typed; 9] = [
    typed(&["gc"], None),
    Typed {
        damaged: Second::Kept,
        ..typed(&["gc"], Some("repack.packKeptObjects"))
    },
    Typed {
        own: "[gc]\n\tbigPackThreshold = 1\n",
        ..typed(&["gc"], Some("gc.bigPackThreshold"))
    },
    typed(&["gc", "--auto"], Some("gc.auto")),
    Typed {
        is_of_every_git: false,
        ..typed(&["maintenance", "run"], Some("maintenance.strategy"))
    },
    Typed {
        damaged: Second::Kept,
        ..typed(&["maintenance", "run"], Some("repack.packKeptObjects"))
    },
    typed(&["maintenance", "run", "--auto"], Some("gc.auto")),
    Typed {
        is_of_every_git: false,
        ..typed(
            &["maintenance", "run", "--auto"],
            Some("maintenance.strategy"),
        )
    },
    typed(&["fetch", "../../../../code", "HEAD"], Some("gc.auto")),
];

const fn typed(arguments: &'static [&'static str], key: Option<&'static str>) -> Typed {
    Typed {
        arguments,
        damaged: Second::Pack,
        own: "",
        key,
        is_of_every_git: true,
    }
}

// REQ-STORE-007, DECISIONS D96 point 10, D102: every copy in the pack is damaged, and the whole ones are single objects. Git goes by
// names in many of its forms: it leaves out what a pack has, and deletes the single copy. With the settings of the store no copy
// goes, whatever a person types, and without the one that a form needs all of them go.
// model: Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_persons_git_keeps_the_last_whole_copy() {
    for (number, program) in gits().iter().enumerate() {
        for one in &TYPED {
            let planted = Planted::new("sha256");
            git(
                &planted.fixture.code,
                &["commit", "-q", "--allow-empty", "-m", "x"],
            );
            plant_many(&planted.store);
            let twice = Twice::new(planted, one.damaged);
            for object in 0..twice.objects.len() {
                twice.harm_in_pack(object);
            }
            let (store, register) = (&twice.planted.store, twice.planted.fixture.register());
            let start = twice.planted.fixture.dir.at("start");
            copy(&register, &start);
            let whole = || {
                let objects = 0..twice.objects.len();
                objects.filter(|object| twice.has_whole(*object)).count()
            };
            let what = format!("{} {:?} {:?}", program.display(), one.arguments, one.key);

            types(program, &twice.planted, one.own, one.arguments);
            assert_eq!(whole(), twice.objects.len(), "{what}");
            if let Some(key) = one.key
                && (number == 0 || one.is_of_every_git)
            {
                copy(&start, &register);
                take_out(store, key);
                types(program, &twice.planted, one.own, one.arguments);
                assert_eq!(whole(), 0, "{what} without it");
            }
        }
    }
}

// REQ-STORE-007, DECISIONS D72 rule 4, D102: a Git that packs the refs has the lock file of a ref that a writer of ours takes for a
// leftover, and puts the ledger back. So the `git maintenance run` of a person packs none, nor does a `git gc`.
// model: Store.TheLedgerOnlyMovesForwards
#[test]
fn a_persons_maintenance_packs_no_refs() {
    for (number, program) in gits().iter().enumerate() {
        for arguments in [&["maintenance", "run"][..], &["gc"]] {
            let is_packed = |without: Option<&str>| {
                let planted = Planted::new("sha1");
                if let Some(key) = without {
                    take_out(&planted.store, key);
                }
                let refs = planted.fixture.refs();
                types(program, &planted, "", arguments);
                assert_eq!(planted.fixture.refs(), refs);
                fs::exists(format!("{}/packed-refs", planted.store)).unwrap()
            };
            assert!(!is_packed(None), "{program:?} {arguments:?}");
            assert!(is_packed(Some("gc.packRefs")), "{program:?} {arguments:?}");
            // The way of the newer Git without a word packs them by a step of its own.
            let is_other_way = number == 0 && arguments[0] == "maintenance";
            assert_eq!(is_packed(Some("maintenance.strategy")), is_other_way);
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D102: a store that an older version made, or that lost a setting, gets what it lacks and
// keeps the other lines. The second repair writes nothing.
// model: Store.RepairOfAnOrderedStoreWritesNothing
#[test]
fn a_store_that_lacks_one_key_gets_it() {
    for program in gits() {
        let planted = Planted::new("sha1");
        repairs(&planted.fixture, &["repair"]);
        let config = format!("{}/config", planted.store);
        let own = fs::read_to_string(&config).unwrap() + "# mine\n[user]\n\tname = \"a # b\"\n";
        for (key, _) in KEYS {
            fs::write(&config, &own).unwrap();
            take_out(&planted.store, key);
            assert_eq!(lacking(&planted.store), [key]);
            let before = fs::read_to_string(&config).unwrap();
            let (ran, _) = with_git(&planted, &program, &["repair"]);
            assert_eq!(
                (ran.status, ran.err.as_str()),
                (0, ""),
                "{key}: {}",
                ran.out
            );
            let packing = "nothing to pack; gave the store the settings that it lacked";
            assert_eq!(says(&ran, "packing"), packing);
            assert_eq!(lacking(&planted.store), [""; 0]);
            assert!(fs::read_to_string(&config).unwrap().starts_with(&before));
            assert_eq!(repairs(&planted.fixture, &["repair"]).out, NOTHING);
        }
        take_all_out(&planted.store);
        let ran = repairs(&planted.fixture, &["repair"]);
        assert!(says(&ran, "packing").ends_with("the settings that it lacked"));
        assert_eq!(lacking(&planted.store), [""; 0]);
    }
}

// REQ-INST-006: settings that cannot be written are named, and the rest is done all the same.
#[test]
fn settings_that_cannot_be_written_are_named() {
    let planted = Planted::new("sha1");
    take_out(&planted.store, "gc.auto");
    let mut machine = Disturbed::new(&planted.fixture.code);
    machine.unwritten = Some("store.git/config");
    let ran = run_on(&["repair"], &mut machine);
    assert_eq!(ran.status, 2);
    assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
    let [remains] = remains(&ran)[..] else {
        panic!("{}", ran.out)
    };
    let start = "the settings that keep a `git gc` of others from harm could not be written: ";
    assert!(remains.starts_with(start), "{remains}");
    assert_eq!(lacking(&planted.store), ["gc.auto"]);
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D76: a `git config` that was killed leaves its file, and every later one refuses. Nobody of
// ours needs it. It can be the one of a person, so it goes on that person's word alone, and until then it is named.
// model: Store.OnlyLeftoversAreRemoved
#[test]
fn the_file_of_a_git_config_goes_on_the_word_of_a_person() {
    for has_locks in [true, false] {
        let planted = Planted::new("sha1");
        let fixture = &planted.fixture;
        repairs(fixture, &["repair"]);
        let file = format!("{}/config.lock", planted.store);
        write(&file, b"of somebody");
        take_out_beside(&planted.store, &file);
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&fixture.code);
            machine.now += 1_000 * 3_600 * 1_000_000_000;
            machine.without_locks = !has_locks;
            machine.drains = true;
            run_on(arguments, &mut machine)
        };
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        run(&["drain"]);
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
        // The settings are written beside it.
        assert_eq!(lacking(&planted.store), [""; 0]);
        for _ in 0..2 {
            let ran = run(&["repair"]);
            let named = format!(
                "the file {file:?} is of a `git config` that is at work or was interrupted; when no other gitregister or Git command is at work in this repository, run 'gitregister repair --nothing-running'"
            );
            assert_eq!(
                (ran.status, remains(&ran)),
                (2, vec![&*named]),
                "{}",
                ran.out
            );
            assert_eq!(fs::read(&file).unwrap(), b"of somebody");
        }
        let ran = run(&["repair", "--nothing-running"]);
        assert_eq!((ran.status, says(&ran, "leftovers")), (0, "removed 1 lock"));
        assert!(!fs::exists(&file).unwrap());
        assert_eq!(run(&["repair"]).out, NOTHING);
    }
}

/// Takes a setting out while the file of a `git config` keeps Git from it.
fn take_out_beside(store: &str, file: &str) {
    let aside = format!("{file}.aside");
    fs::rename(file, &aside).unwrap();
    take_out(store, "gc.packRefs");
    fs::rename(aside, file).unwrap();
}

/// A drain that was killed so many seconds ago on a file system without locks: what it says of itself.
fn announcement(fixture: &Fixture, now: u64, seconds: u64) -> String {
    let began = now - seconds * 1_000_000_000;
    let path = format!(
        "{}/state/drains/{began:020}-0011223344556677",
        fixture.register()
    );
    write(&path, b"");
    path
}

// REQ-INST-006, REQ-STORE-007, ARCHITECTURE section 5.1 "The order of repair": while `repair` drains it has no lock, and a writer can
// come, leave half a capture and other things, and be killed. What `repair` says it found out after that.
// model: Store.RepairSaysInOrderOnlyWhenItIs, Store.NoLeftoverStays
#[test]
fn a_writer_that_dies_while_repair_waits_is_not_passed_over() {
    for is_set_aside in [true, false] {
        // The first hold, that of the drain, and the last one.
        for at in 1..=3 {
            let planted = Planted::new("sha1");
            let fixture = &planted.fixture;
            fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
            if is_set_aside {
                move_aside(fixture, 1);
            }
            let store = planted.store.clone();
            let mut locks = 0;
            let mut machine = Disturbed::new(&fixture.code);
            machine.drains = true;
            machine.before_lock = Some(Box::new(move || {
                locks += 1;
                if locks == at {
                    let text = b"{\"kind\":\"prompt\",\"text\":\"half\"}\n";
                    session_commit(&store, &manifest(&session(4), 4, text), text);
                    leave_everything(&store);
                }
            }));
            let ran = run_on(&["repair"], &mut machine);
            assert_eq!(machine.locked, 3, "{}", ran.out);
            drop(machine);
            let what = format!("{at} {is_set_aside}: {}{}", ran.out, ran.err);
            assert_eq!(ran.status, 0, "{what}");
            // What came before the drain of `repair` had the lock that one took away itself.
            let removed = ["removed 1 temporary ref", "none to remove"][usize::from(at == 2)];
            assert!(says(&ran, "leftovers").starts_with(removed), "{what}");
            let completed = "completed 1 capture, which had no entry in the ledger";
            assert_eq!(says(&ran, "captures"), completed, "{what}");
            assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE], "{what}");
            assert!(fixture.queued().is_empty(), "{what}");
            fixture.wait_for_lock();
            let again = fixture.run(&["repair"]);
            assert_eq!((again.status, again.out.as_str()), (0, NOTHING), "{what}");
            assert_eq!(planted.verify().status, 0, "{what}");
        }
    }
}

// REQ-INST-006, REQ-NFR-004: the lock does not come back after the drain. What was done is said, and of the rest that nobody looked.
#[test]
fn what_nobody_looked_at_is_not_called_in_order() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    leave(&planted.store, "packed-refs.lock");
    fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
    let mut other = crate::real(&fixture.code);
    let path = fixture.layout().lock();
    let mut locks = 0;
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    machine.contends = true;
    machine.before_lock = Some(Box::new(move || {
        locks += 1;
        if locks == 3 {
            crate::take(&mut other, &path);
        }
    }));
    let ran = run_on(&["repair"], &mut machine);
    drop(machine);
    assert_eq!(ran.status, 2, "{}", ran.out);
    assert_eq!(says(&ran, "leftovers"), "removed 1 lock");
    assert_eq!(says(&ran, "events"), "none had failed");
    let unseen = "not looked at, because another gitregister command is running; try again";
    for step in ["captures", "caches", "sessions"] {
        assert_eq!(says(&ran, step), unseen);
    }
    assert_eq!(says(&ran, "packing"), "not done");
    let line = "the store cannot be looked at: another gitregister command is running; try again; run this again later";
    assert_eq!(remains(&ran), [line]);
    assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
}

// REQ-INST-006, DECISIONS D85: without locks what a killed drain said of itself keeps the others away for an hour, that of `repair`
// too. On the word of a person it goes before `repair` drains, so one run is enough.
// model: Store.NoLeftoverStays, Drain.QueuedIsNeverLost
#[test]
fn a_killed_drain_is_not_in_the_way_when_nothing_is_running() {
    for is_set_aside in [true, false] {
        let fixture = Fixture::with_store("sha1");
        fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
        if is_set_aside {
            move_aside(&fixture, 1);
        }
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&fixture.code);
            machine.without_locks = true;
            machine.drains = true;
            run_on(arguments, &mut machine)
        };
        let now = Disturbed::new(&fixture.code).now;
        let note = announcement(&fixture, now, 300);
        let ran = run(&["repair"]);
        assert_eq!(ran.status, 2);
        let busy = "another gitregister command is running; then run this again";
        assert!(
            remains(&ran).iter().any(|line| line.ends_with(busy)),
            "{}",
            ran.out
        );
        assert_eq!(fixture.queued(), [name(1)]);
        assert!(fs::exists(&note).unwrap());

        let ran = run(&["repair", "--nothing-running"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(says(&ran, "leftovers"), "removed 1 note of a drain");
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
        assert!(fixture.queued().is_empty());
        assert_eq!(fixture.names("state/drains"), [""; 0]);
        assert_eq!(run(&["repair", "--nothing-running"]).out, NOTHING);
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D76, D85: everything at once that a killed writer, drain, `git gc` or `git config` leaves. One
// run on the word of a person, in which nothing is killed, leaves none of it: no event waits or is set aside, no capture is half
// done, and the store has its settings.
// model: Store.NoLeftoverStays
#[test]
fn one_undisturbed_run_on_the_word_leaves_nothing() {
    for (has_locks, format) in [
        (true, "sha1"),
        (false, "sha1"),
        (true, "sha256"),
        (false, "sha256"),
    ] {
        let mut planted = Planted::new(format);
        half_done(&mut planted, 1);
        take_all_out(&planted.store);
        LEFTOVERS
            .into_iter()
            .for_each(|(path, _)| leave(&planted.store, path));
        let blob = plant::object(&planted.store, "blob", b"in a pack without its index");
        let packs = format!("{}/objects/pack/pack", planted.store);
        let pack = git_with(
            &planted.store,
            &["pack-objects", "-q", &packs],
            blob.as_bytes(),
        );
        fs::remove_file(format!("{packs}-{}.idx", pack.trim())).unwrap();
        let fixture = &planted.fixture;
        let (first, second) = (claude(CLAUDE_ID), codex(CODEX_ID));
        fixture.stop(1, &first, &fixture.place("p/s.jsonl", CLAUDE));
        move_aside(fixture, 1);
        fixture.stop(2, &second, &fixture.place("c/s.jsonl", CODEX));
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&fixture.code);
            machine.without_locks = !has_locks;
            machine.drains = true;
            run_on(arguments, &mut machine)
        };
        let now = Disturbed::new(&fixture.code).now;
        announcement(fixture, now, 300);

        let ran = run(&["repair", "--nothing-running"]);
        let what = format!("{has_locks}: {}{}", ran.out, ran.err);
        assert_eq!(ran.status, 0, "{what}");
        let removed = "removed 1 temporary ref, 6 locks, 1 crash report, 4 unfinished files, 1 unfinished signature, 1 note of a drain; made the index of 1 pack that had none";
        assert_eq!(says(&ran, "leftovers"), removed, "{what}");
        assert_eq!(
            says(&ran, "events"),
            "put back 1 event: 1 settled, 0 wait, 0 failed again"
        );
        assert!(fixture.queued().is_empty() && fixture.names("events/failed").is_empty());
        assert_eq!(fixture.stored(&first), [CLAUDE], "{what}");
        assert_eq!(fixture.stored(&second).len(), 1, "{what}");
        assert_eq!(lacking(&planted.store), [""; 0]);
        assert_eq!(fixture.names("state/drains"), [""; 0]);
        assert_eq!(run(&["repair"]).out, NOTHING, "{what}");
        assert_eq!(planted.verify().status, 0, "{what}");
    }
}

// REQ-INST-006: what keeps the drain of `repair` from its work is said too when no event was set aside.
#[test]
fn events_that_wait_and_cannot_be_handled_are_named() {
    let fixture = Fixture::with_store("sha1");
    fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
    let setting = "register.maxTranscriptBytes";
    git(&fixture.code, &["config", setting, "much"]);
    let ran = fixture.run(&["repair"]);
    assert_eq!((ran.status, says(&ran, "events")), (2, "none had failed"));
    let [remains] = remains(&ran)[..] else {
        panic!("{}", ran.out)
    };
    let start = format!("the events that wait cannot be handled: {setting}");
    assert!(remains.starts_with(&start), "{remains}");
    assert_eq!(fixture.queued(), [name(1)]);
}

// REQ-INST-006, REQ-CAPTURE-008: an event waits, and its try in the drain of `repair` fails, for the third time it is set aside by it.
// Nothing is called in order over it. One that nobody tries now, because capture is paused, is no failure.
#[test]
fn events_that_fail_while_repair_drains_are_named() {
    let fixture = Fixture::with_store("sha1");
    let session = claude("gone");
    fixture.stop(1, &session, &fixture.of_agent("p/gone"));
    let aside = format!("{}/events/failed", fixture.register());
    let named = format!(
        "1 event that waited failed; 'gitregister status' shows what failed last; when it is put right, run this again, and remove from {aside:?} what cannot be"
    );
    for tries in 1..=3 {
        let ran = fixture.run(&["repair"]);
        assert_eq!((ran.status, says(&ran, "events")), (2, "none had failed"));
        assert_eq!(remains(&ran), [&*named], "{tries}");
        assert_eq!(fixture.queued().len(), usize::from(tries < 3));
    }
    assert_eq!(fixture.names("events/failed"), [name(1)]);
    // What was wrong is put right, and that is in order.
    fixture.place("p/gone", CLAUDE);
    let ran = repairs(&fixture, &["repair"]);
    let settled = "put back 1 event: 1 settled, 0 wait, 0 failed again";
    assert_eq!(says(&ran, "events"), settled);

    fixture.stop(2, &claude("away"), &fixture.of_agent("p/away"));
    assert_eq!(fixture.run(&["repair"]).status, 2);
    write(&format!("{}/state/paused", fixture.register()), b"");
    repairs(&fixture, &["repair"]);
    assert_eq!(fixture.queued(), [name(2)]);
}

// REQ-INST-006: Git could not be asked about the single files at the first look, so nothing was drained, and at the second it could.
// The events are not called handled, and the next run does it.
#[test]
fn events_that_were_passed_over_are_named() {
    for is_set_aside in [true, false] {
        let fixture = Fixture::with_store("sha1");
        fixture.imported(EXAMPLE);
        fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
        if is_set_aside {
            move_aside(&fixture, 1);
        }
        put(&file_of(&fixture.store(), &"12".repeat(20)), b"garbage");
        let mut machine = Disturbed::new(&fixture.code);
        machine.drains = true;
        machine.loses = Some(("Loose: git", 0, Lost::Killed));
        let ran = run_on(&["repair"], &mut machine);
        drop(machine);
        assert_eq!(ran.status, 2, "{}", ran.out);
        assert!(says(&ran, "events").starts_with("not looked at"));
        let line = "the events that wait or were set aside were not looked at; run this again";
        assert_eq!(remains(&ran), [line]);
        assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
        let events = [fixture.queued(), fixture.names("events/failed")].concat();
        assert_eq!(events.len(), 1);
        repairs(&fixture, &["repair"]);
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
    }
}

// REQ-INST-006: a `git gc` of somebody else was at work when ours began, and ended right after Git refused ours. `repair` packs after it,
// and does not say that memory or the disk is short.
#[test]
fn a_gc_that_ends_meanwhile_is_not_in_the_way() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let file = format!("{}/gc.pid", planted.store);
        write(&file, b"1 another-machine");
        let ends = planted.fixture.dir.at("ends/git");
        let script = format!(
            "#!/bin/sh\n'{}' \"$@\"; status=$?\ncase \" $* \" in *' gc '*) rm -f '{file}';; esac\nexit $status\n",
            program.display()
        );
        crate::support::put_program(&ends, script, 0o755);
        let (ran, commands) = with_git(&planted, Path::new(&ends), &["repair"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
        let is_gc = |command: &&String| command.contains(" gc ");
        assert_eq!(commands.iter().filter(is_gc).count(), 2);
        assert_eq!(planted.verify().status, 0);
    }
}

// REQ-INST-006, DECISIONS D101: each run that had the lock names a ref that is in the way, also one that did not get it back after its
// drain.
#[test]
fn a_ref_in_the_way_is_named_when_the_lock_stays_away() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    let blob = plant::object(&planted.store, "blob", b"x");
    plant::point(&planted.store, "refs/register/sessions/cd", &blob);
    fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
    let mut other = crate::real(&fixture.code);
    let path = fixture.layout().lock();
    let mut locks = 0;
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    machine.contends = true;
    machine.before_lock = Some(Box::new(move || {
        locks += 1;
        if locks == 3 {
            crate::take(&mut other, &path);
        }
    }));
    let ran = run_on(&["repair"], &mut machine);
    drop(machine);
    assert_eq!(ran.status, 2);
    let remains = remains(&ran);
    assert_eq!(remains.len(), 2, "{}", ran.out);
    assert!(remains[0].starts_with("refs/register/sessions/cd is in the way of a ref"));
    assert!(remains[1].starts_with("the store cannot be looked at"));
}
