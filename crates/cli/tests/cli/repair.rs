//! `repair`: what it puts right, what it leaves and says, and that a second one has nothing to do.

mod beside;
mod in_pack;
mod reading;
mod strangers;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use register_core::event::Phase;
use register_core::json::Json;
use register_core::record::{Body, Record, Tombstone};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::{Disturbed, Fault};
use crate::doctor::{LEFTOVERS, leave};
use crate::drain::commits::BEGIN;
use crate::drain::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::import::EXAMPLE;
use crate::make::{at, commit, entry, link, manifest, session};
use crate::plant::{self, file, git_with, record_path, session_commit, session_files};
use crate::processes::{Counted, gits};
use crate::verify::{Planted, TRANSCRIPT, of, results};
use crate::{Fixture, Ran, copy, differences, everything, git, run_on, write};

/// What `repair` says when it finds nothing.
const NOTHING: &str = "leftovers   none to remove\n\
     captures    none was half done\n\
     caches      none to remove\n\
     sessions    all valid\n\
     events      none had failed\n\
     packing     nothing to pack\n";

/// What a line of a step says.
fn says<'a>(ran: &'a Ran, step: &str) -> &'a str {
    crate::row(&ran.out, step)
}

fn remains(ran: &Ran) -> Vec<&str> {
    let lines = ran.out.lines();
    lines
        .filter_map(|line| line.strip_prefix("  remains: "))
        .collect()
}

/// A repair that puts everything in order, and another one that has nothing to do and changes no file.
#[track_caller]
fn repairs(fixture: &Fixture, arguments: &[&str]) -> Ran {
    let ran = fixture.run(arguments);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let before = fixture.everything();
    fixture.wait_for_lock();
    let again = fixture.run(arguments);
    assert_eq!((again.status, again.err.as_str()), (0, ""));
    assert_eq!(again.out, NOTHING);
    let left = differences(&before, &fixture.everything());
    assert!(left.is_empty(), "the second one wrote:\n{left}");
    ran
}

/// Takes the entry of this session away, as a Git does that is killed between two refs.
fn half_done(planted: &mut Planted, number: u64) -> Record {
    let own = entry(&manifest(&session(number), number, TRANSCRIPT));
    planted
        .files
        .retain(|file| file.path != own.path().as_bytes());
    planted.head = plant::commit(&planted.store, &planted.files);
    plant::point(&planted.store, LEDGER_REF, planted.head.as_str());
    own
}

fn ledger_paths(store: &str) -> Vec<String> {
    let printed = git(store, &["ls-tree", "-r", "--name-only", LEDGER_REF]);
    printed.lines().map(str::to_string).collect()
}

/// The file that a `git gc` makes first. Beside it no Git packs, and only the word of a person has it removed.
const GC_LOCK: &str = "gc.pid.lock";

/// Leaves everything that a killed writer can leave, with and without Git's own names for it, but for that file.
fn leave_everything(store: &str) {
    for (path, _) in LEFTOVERS {
        if path != GC_LOCK {
            leave(store, path);
        }
    }
}

// REQ-INST-006, REQ-STORE-007, REQ-LEDGER-003: every kind of leftover and a half-done capture at once. Then the register is
// whole, and the next one has nothing to do.
#[test]
fn everything_that_a_killed_writer_left_is_put_in_order() {
    for format in ["sha1", "sha256"] {
        let mut planted = Planted::new(format);
        let expected = ledger_paths(&planted.store);
        half_done(&mut planted, 1);
        let ran = planted.verify();
        assert_eq!(results(&ran), ["pass", "pass", "not checked", "fail"]);
        leave_everything(&planted.store);
        // Killed between creating the importer's empty file and taking its name away.
        let input = format!("{}/objects/tmp_obj_input.123.0", planted.store);
        fs::write(&input, b"").unwrap();

        let ran = repairs(&planted.fixture, &["repair"]);
        assert!(!fs::exists(input).unwrap());
        // Git itself takes the `gc.pid` over, which names no process.
        assert!(!fs::exists(format!("{}/gc.pid", planted.store)).unwrap());
        let removed = "removed 1 temporary ref, 4 locks, 1 crash report, 5 unfinished files, 1 unfinished signature";
        assert_eq!(says(&ran, "leftovers"), removed);
        let completed = "completed 1 capture, which had no entry in the ledger";
        assert_eq!(says(&ran, "captures"), completed);
        assert_eq!(says(&ran, "caches"), "none to remove");
        assert_eq!(says(&ran, "sessions"), "all valid");
        assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
        assert_eq!(ran.out.lines().count(), 6);

        assert_eq!(ledger_paths(&planted.store), expected);
        let ran = planted.verify();
        assert_eq!(results(&ran), ["pass", "pass", "not checked", "pass"]);
    }
}

// REQ-STORE-007, DECISIONS D29: a capture whose content arrived and whose entry did not, with and without any ledger. The
// entry is the one that the capture would have made, and it needs no source file.
#[test]
fn a_capture_without_its_entry_is_completed_from_the_store() {
    for has_ledger in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let store = fixture.store();
        if has_ledger {
            let files = [plant::ledger_format(), of(&link(1, 1, 0))];
            let head = plant::commit(&store, &files);
            plant::point(&store, LEDGER_REF, head.as_str());
        }
        fixture.imported(EXAMPLE);
        let expected = ledger_paths(&store);
        let own = session_ref(crate::import::key().id().as_str()).unwrap();
        let content = git(&store, &["rev-parse", &own]);
        match has_ledger {
            true => git(
                &store,
                &["update-ref", LEDGER_REF, &format!("{LEDGER_REF}^")],
            ),
            false => git(&store, &["update-ref", "-d", LEDGER_REF]),
        };
        fs::remove_file(fixture.transcript()).unwrap();
        repairs(&fixture, &["repair"]);
        assert_eq!(ledger_paths(&store), expected);
        assert_eq!(git(&store, &["rev-parse", &own]), content);
        // An import of the same file has nothing to add.
        let out = fixture.imported(EXAMPLE);
        assert_eq!(crate::import::word(&out), "unchanged");
    }
}

// REQ-STORE-007, DECISIONS D29: the other half. The content is not here, and only the source file can bring it back.
#[test]
fn an_entry_without_its_content_is_left_as_it_is() {
    let planted = Planted::new("sha1");
    let name = session_ref(session(1).id().as_str()).unwrap();
    git(&planted.store, &["update-ref", "-d", &name]);
    let before = ledger_paths(&planted.store);
    repairs(&planted.fixture, &["repair"]);
    assert_eq!(ledger_paths(&planted.store), before);
}

// REQ-INST-006, REQ-STORE-007: what was purged or scrubbed gets no entry. That its content is still here is said.
#[test]
fn a_tombstone_keeps_a_capture_from_being_completed() {
    let snapshot = manifest(&session(1), 1, TRANSCRIPT).snapshot_id().clone();
    for snapshot in [None, Some(snapshot)] {
        let mut planted = Planted::new("sha1");
        half_done(&mut planted, 1);
        let tombstone = Tombstone::new(session(1), snapshot, at(0));
        planted.add([of(&Record::new(Body::Tombstone(tombstone)).unwrap())]);
        let before = ledger_paths(&planted.store);
        let refs = planted.fixture.refs();
        let ran = planted.fixture.run(&["repair"]);
        assert_eq!(ran.status, 2);
        let line = "none was half done; 1 transcript of a purged or scrubbed capture still here";
        assert_eq!(says(&ran, "captures"), line);
        assert_eq!(remains(&ran).len(), 1);
        assert!(
            ran.out.contains("gitregister purge <session>"),
            "{}",
            ran.out
        );
        assert!(
            ran.out.contains("gitregister scrub <session>"),
            "{}",
            ran.out
        );
        assert_eq!(ledger_paths(&planted.store), before);
        assert_eq!(planted.fixture.refs(), refs);
    }
    // One of another snapshot is no obstacle.
    let mut planted = Planted::new("sha1");
    let own = half_done(&mut planted, 1);
    let other = manifest(&session(1), 9, TRANSCRIPT).snapshot_id().clone();
    let tombstone = Tombstone::new(session(1), Some(other), at(0));
    planted.add([of(&Record::new(Body::Tombstone(tombstone)).unwrap())]);
    repairs(&planted.fixture, &["repair"]);
    assert!(ledger_paths(&planted.store).contains(&own.path().to_string()));
}

// REQ-NFR-007: a record of a newer version about the session can be the entry that seems to be missing.
#[test]
fn a_session_with_records_of_a_newer_format_is_not_completed() {
    let mut planted = Planted::new("sha1");
    let own = half_done(&mut planted, 1);
    let newer = String::from_utf8(own.encode().to_vec()).unwrap();
    let newer = newer.replace("\"v\":1", "\"v\":2");
    let directory = own.path().rsplit_once('/').unwrap().0;
    let path = record_path("links", commit(1).as_str(), newer.as_bytes());
    let hash = path.rsplit_once('/').unwrap().1;
    planted.add([file(format!("{directory}/{hash}"), &newer)]);
    let before = ledger_paths(&planted.store);
    let ran = repairs(&planted.fixture, &["repair"]);
    assert_eq!(says(&ran, "captures"), "none was half done");
    assert_eq!(ledger_paths(&planted.store), before);
}

// REQ-INST-006: a session that is not valid is named with its ref and commit, and stays. A capture of it that has no entry
// gets none, because nobody knows what was recorded.
#[test]
fn a_session_that_is_not_valid_is_named_and_left() {
    let own = manifest(&session(1), 1, TRANSCRIPT);
    let mut flipped = TRANSCRIPT.to_vec();
    flipped[3] ^= 1;
    for (transcript, words) in [
        (flipped, "another hash than its manifest says"),
        (b"short".to_vec(), "another size than its manifest says"),
    ] {
        let mut planted = Planted::new("sha1");
        half_done(&mut planted, 1);
        let half = half_done(&mut planted, 2);
        let commit = session_commit(&planted.store, &own, &transcript);
        let refs = git(&planted.store, &["for-each-ref", "refs/register/sessions"]);
        let ran = planted.fixture.run(&["repair"]);
        assert_eq!(ran.status, 2);
        assert_eq!(
            ran.err,
            "gitregister: 1 thing remains that 'repair' cannot put right. The output says what to do about each.\n"
        );
        assert_eq!(says(&ran, "sessions"), "1 session not valid");
        let name = session_ref(session(1).id().as_str()).unwrap();
        let start = format!("{name} (commit {})", commit.as_str());
        let remains = remains(&ran);
        assert!(
            remains.len() == 1 && remains[0].starts_with(&start),
            "{}",
            ran.out
        );
        assert!(remains[0].contains(words), "{}", ran.out);
        // The other one is completed all the same.
        let paths = ledger_paths(&planted.store);
        assert!(paths.contains(&half.path().to_string()));
        assert!(!paths.contains(&entry(&own).path().to_string()));
        let now = git(&planted.store, &["for-each-ref", "refs/register/sessions"]);
        assert_eq!(now, refs);
        // Nothing more to do, and it is said again.
        let before = planted.fixture.everything();
        planted.fixture.wait_for_lock();
        let again = planted.fixture.run(&["repair"]);
        assert_eq!(again.status, 2);
        let left = differences(&before, &planted.fixture.everything());
        assert!(left.is_empty(), "the second one wrote:\n{left}");
    }
}

// REQ-INST-006: objects that are lost. Nothing is made worse: Git is not asked to pack, no ref goes, and the rest is done.
#[test]
fn a_store_with_lost_objects_loses_nothing_more() {
    let mut planted = Planted::new("sha1");
    let half = half_done(&mut planted, 2);
    let name = session_ref(session(1).id().as_str()).unwrap();
    let commit = git(&planted.store, &["rev-parse", &name]);
    let commit = commit.trim();
    fs::remove_file(format!(
        "{}/objects/{}/{}",
        planted.store,
        &commit[..2],
        &commit[2..]
    ))
    .unwrap();
    leave_everything(&planted.store);
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!(ran.status, 2);
    assert!(says(&ran, "leftovers").starts_with("removed "));
    assert!(ledger_paths(&planted.store).contains(&half.path().to_string()));
    let packing = "not done, because objects are missing or a ref is damaged";
    assert_eq!(says(&ran, "packing"), packing);
    let [remains] = remains(&ran)[..] else {
        panic!("{}", ran.out)
    };
    assert!(
        remains.contains(&format!("{name} (commit {commit})")),
        "{remains}"
    );
    // The advice works: without the ref everything is in order.
    let ref_file = format!("{}/{name}", planted.store);
    assert_eq!(fs::read_to_string(&ref_file).unwrap().trim(), commit);
    let first = "; if a pack or a file was moved out of this store, copy it back while no other gitregister or Git command is at work in it, and run 'gitregister repair' again; else if you have its transcript file, run '";
    assert!(remains.contains(first), "{remains}");
    let command = for_import(remains);
    assert!(in_a_shell(command), "{command}");
    repairs(&planted.fixture, &["repair"]);

    // A ledger that leads nowhere, or is no ref at all.
    for content in ["1111111111111111111111111111111111111111\n", "garbage\n"] {
        let planted = Planted::new("sha1");
        let ledger = format!("{}/{LEDGER_REF}", planted.store);
        fs::write(&ledger, content).unwrap();
        let ran = planted.fixture.run(&["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        assert!(ran.out.contains(LEDGER_REF), "{}", ran.out);
        assert_eq!(says(&ran, "packing"), packing);
        assert_eq!(fs::read_to_string(&ledger).unwrap(), content);
    }
    // The ref of a session that is none.
    let planted = Planted::new("sha1");
    let path = format!("{}/{name}", planted.store);
    fs::write(&path, "").unwrap();
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!(ran.status, 2);
    assert!(
        ran.out.contains(&format!("{name}: not a readable ref")),
        "{}",
        ran.out
    );
    assert_eq!(says(&ran, "packing"), packing);
    fs::remove_file(&path).unwrap();
    repairs(&planted.fixture, &["repair"]);
}

// REQ-INST-006, REQ-NFR-007: a session of a newer version is none that is damaged.
#[test]
fn a_session_of_a_newer_version_is_left() {
    let planted = Planted::new("sha1");
    let files = [file("format", "gitregister-session 9\n")];
    plant::session_at(&planted.store, &session(1), 1, &files);
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let line = "all valid; 1 session of a newer gitregister not looked at";
    assert_eq!(says(&ran, "sessions"), line);
}

// REQ-INST-006, FORMATS section 6: a cache that nobody can read or that is about something that is not here goes. Everything
// else under `state/` stays, and also what a newer version wrote.
#[test]
fn caches_that_are_of_no_use_are_removed() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let state = format!("{}/state", fixture.register());
    let own = fs::read(fixture.state_file()).unwrap();
    let captured = |number: u64| format!("{state}/captured/{}", session(number).id().as_str());
    let head = git(fixture.store(), &["rev-parse", LEDGER_REF]);
    let verified = |commit: &str| format!(r#"{{"commit":"{commit}","t":"verified","v":1}}"#);

    let removed: [(String, Vec<u8>); 4] = [
        (captured(1), b"garbage".to_vec()),
        (captured(2), Vec::new()),
        // In order, and about a session that is nowhere.
        (captured(3), own.clone()),
        (
            format!("{state}/verified"),
            verified(&"1".repeat(40)).into_bytes(),
        ),
    ];
    let kept: [(String, Vec<u8>); 4] = [
        (captured(4), br#"{"t":"captured","v":2}"#.to_vec()),
        (format!("{state}/captured/readme"), b"garbage".to_vec()),
        (format!("{state}/other"), b"garbage".to_vec()),
        (
            format!("{state}/captured/{}.tmp", session(1).id().as_str()),
            b"garbage".to_vec(),
        ),
    ];
    for (path, content) in removed.iter().chain(&kept) {
        write(path, content);
    }
    let ran = fixture.run(&["repair"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let line = "removed 4 files; a command that needs such a file makes it again; 1 file of a newer gitregister left";
    assert_eq!(says(&ran, "caches"), line);
    for (path, _) in &removed {
        assert!(fs::metadata(path).is_err(), "{path}");
    }
    for (path, content) in &kept {
        assert_eq!(&fs::read(path).unwrap(), content, "{path}");
    }
    assert_eq!(fs::read(fixture.state_file()).unwrap(), own);

    // The note about a commit that is here stays, garbage goes, and one of a newer version stays.
    for (content, is_kept) in [
        (verified(head.trim()), true),
        ("garbage".to_string(), false),
        (verified(head.trim()).replace("\"v\":1", "\"v\":2"), true),
    ] {
        write(&format!("{state}/verified"), content.as_bytes());
        assert_eq!(fixture.run(&["repair"]).status, 0);
        let left = fs::read_to_string(format!("{state}/verified"));
        assert_eq!(left.ok(), is_kept.then_some(content));
    }
    let ran = fixture.run(&["repair"]);
    let line = "none to remove; 2 files of a newer gitregister left";
    assert_eq!(says(&ran, "caches"), line);
    // One that is larger than any that was ever written, which nobody reads.
    write(&format!("{state}/verified"), &vec![b' '; 70_000]);
    let ran = fixture.run(&["repair"]);
    assert!(
        says(&ran, "caches").starts_with("removed 1 file; "),
        "{}",
        ran.out
    );
    assert!(fs::metadata(format!("{state}/verified")).is_err());

    // The session is known by the ledger alone.
    git(
        fixture.store(),
        &[
            "update-ref",
            "-d",
            &session_ref(crate::import::key().id().as_str()).unwrap(),
        ],
    );
    write(&captured(3), &own);
    assert_eq!(fixture.run(&["repair"]).status, 0);
    assert_eq!(fs::read(fixture.state_file()).unwrap(), own);
    assert!(fs::metadata(captured(3)).is_err());

    // Something that is no file cannot go, and nothing in it is touched.
    write(&format!("{}/x", captured(1)), b"y");
    let ran = fixture.run(&["repair"]);
    assert_eq!((ran.status, remains(&ran).len()), (2, 1));
    assert_eq!(fs::read(format!("{}/x", captured(1))).unwrap(), b"y");
}

// REQ-INST-006: a session that is here and that the ledger does not name, because it cannot be completed. Its file stays.
#[test]
fn a_cache_of_a_session_that_cannot_be_completed_stays() {
    let mut planted = Planted::new("sha1");
    half_done(&mut planted, 1);
    session_commit(&planted.store, &manifest(&session(1), 1, TRANSCRIPT), b"x");
    let other = Fixture::with_store("sha1");
    other.imported(EXAMPLE);
    let id = session(1);
    let path = format!(
        "{}/state/captured/{}",
        planted.fixture.register(),
        id.id().as_str()
    );
    write(&path, &fs::read(other.state_file()).unwrap());
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!((ran.status, says(&ran, "caches")), (2, "none to remove"));
    assert!(fs::metadata(&path).is_ok());
}

// REQ-INST-006, REQ-NFR-007: whichever call of Git fails, that is named and never shown as done. The tests that stop a
// repair have the other calls. What fails before the lock is taken decides nothing: the same is asked again with the lock.
#[test]
fn a_failure_is_never_shown_as_done() {
    let mut planted = Planted::new("sha1");
    half_done(&mut planted, 1);
    git(&planted.store, &["gc", "--quiet"]);
    let register = planted.fixture.register();
    let start = planted.fixture.dir.at("start");
    copy(&register, &start);
    let mut machine = Disturbed::new(&planted.fixture.code);
    let undisturbed = run_on(&["repair"], &mut machine);
    assert_eq!(undisturbed.status, 0);
    let calls = std::mem::take(&mut machine.of_git);
    let first_with_lock = calls[machine.git_before_lock[0]];
    drop(machine);
    assert!(calls.len() > 10);
    for at in calls {
        copy(&start, &register);
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.fault = Some((at, Fault::Fails));
        let ran = run_on(&["repair"], &mut machine);
        let is_same = at < first_with_lock && ran.out == undisturbed.out;
        assert!(machine.failed_git, "{at}");
        assert!(ran.status == 2 || is_same, "{at}: {}", ran.out);
    }
}

// REQ-INST-006: a file that cannot be removed is named, and so is what the system says about it.
#[test]
fn a_leftover_that_cannot_be_removed_is_named_with_the_reason() {
    use std::os::unix::fs::PermissionsExt;
    let planted = Planted::new("sha1");
    leave(&planted.store, "objects/pack/tmp_pack_x");
    let packs = format!("{}/objects/pack", planted.store);
    let allow = |mode| fs::set_permissions(&packs, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let ran = planted.fixture.run(&["repair"]);
    allow(0o700);
    assert_eq!((ran.status, says(&ran, "leftovers")), (2, "none to remove"));
    let remains = remains(&ran);
    assert!(
        remains[0].starts_with("1 unfinished file could not be removed"),
        "{}",
        ran.out
    );
    assert!(
        remains[1].starts_with("not all of the store could be tidied"),
        "{}",
        ran.out
    );
    repairs(&planted.fixture, &["repair"]);
}

/// The command that a line gives for a ref, up to what it says of the consequences.
fn command_for_ref(line: &str) -> &str {
    let (_, rest) = line.split_once(" with: ").unwrap();
    // One that leads nowhere has nothing that goes with it.
    rest.split("; what ").next().unwrap()
}

/// The command that a line about a session gives, after which its transcript file is imported.
fn for_import(line: &str) -> &str {
    let (_, rest) = line.split_once("transcript file, run '").unwrap();
    rest.split_once("' and import the file again").unwrap().0
}

/// Runs a printed line as a person does who copies it into a shell.
fn in_a_shell(line: &str) -> bool {
    let shell = std::process::Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", line])
        .output();
    shell.unwrap().status.success()
}

// REQ-INST-006, DECISIONS D101: a ref that keeps Git from making one of the register is named with the command that deletes it.
// gitregister leaves it, on the word of a person too.
// model: Store.ARefOfOthersIsLeftToThem
#[test]
fn a_ref_in_the_way_stays_and_the_command_is_named() {
    let planted = Planted::new("sha1");
    let name = "refs/register/sessions/cd";
    let blob = plant::object(&planted.store, "blob", b"x");
    plant::point(&planted.store, name, &blob);
    let refs = planted.fixture.refs();
    let git = format!("git --git-dir='{}'", planted.store);
    let delete = format!("{git} update-ref --no-deref -d '{name}' {blob}");
    let expected = format!(
        "{name} is in the way of a ref of the register, which Git cannot write; this version of gitregister did not make it and does not remove it; if a newer gitregister made it, use that version; if nothing needs it, delete it with: {delete}; what only it leads to then goes with the next packing (to keep that, run first: {git} bundle create <file> '{name}')"
    );
    for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
        let ran = planted.fixture.run(arguments);
        assert_eq!((ran.status, says(&ran, "leftovers")), (2, "none to remove"));
        assert_eq!(remains(&ran), [&expected]);
        assert_eq!(planted.fixture.refs(), refs);
    }
    assert_eq!(command_for_ref(&expected), delete);
    assert!(in_a_shell(&delete));
    repairs(&planted.fixture, &["repair"]);
}

// REQ-INST-006, DECISIONS D101: refs under `refs/register/tmp/` that this version did not make. They are counted, and there is
// nothing to do about them.
#[test]
fn strange_refs_stay_and_are_mentioned() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let blob = plant::object(&store, "blob", b"x");
    let names = ["refs/register/tmp/a/b", "refs/register/tmp/1-2-3/other/x"];
    for (count, name) in names.into_iter().enumerate() {
        plant::point(&store, name, &blob);
        let refs = fixture.refs();
        for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
            let ran = fixture.run(arguments);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
            let counted = ["1 ref", "2 refs"][count];
            let does = ["does", "do"][count];
            let line = format!(
                "none to remove; {counted} under refs/register/tmp/ not made by this version left, which {does} no harm"
            );
            assert_eq!(says(&ran, "leftovers"), line);
            assert_eq!(fixture.refs(), refs);
        }
    }
}

// REQ-INST-006, DECISIONS D101: the same for a name that no file can have on some file systems.
#[test]
fn a_strange_ref_whose_name_is_not_text_stays() {
    let planted = Planted::new("sha1");
    let blob = plant::object(&planted.store, "blob", b"x");
    plant::point_packed(&planted.store, b"refs/register/tmp/a\xff", &blob);
    let packed = format!("{}/packed-refs", planted.store);
    let before = fs::read(&packed).unwrap();
    // `git gc` writes that file anew, with all refs in it.
    let line = [blob.as_bytes(), b" refs/register/tmp/a\xff\n"].concat();
    for arguments in [&["repair", "--nothing-running"][..], &["repair"]] {
        let ran = planted.fixture.run(arguments);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert!(
            says(&ran, "leftovers").starts_with("none to remove; 1 ref under refs/register/tmp/"),
            "{}",
            ran.out
        );
        let now = fs::read(&packed).unwrap();
        assert!(now.windows(line.len()).any(|part| part == line));
    }
    assert!(before.windows(line.len()).any(|part| part == line));
    assert_eq!(planted.verify().status, 0);
}

// REQ-INST-006, DECISIONS D35: where there are no locks, somebody else can be at work, and only what is old goes. What stays
// is named with the command that removes it.
#[test]
fn without_locks_what_is_young_stays_until_a_person_says_that_nothing_is_running() {
    let planted = Planted::new("sha1");
    leave_everything(&planted.store);
    leave(&planted.store, GC_LOCK);
    // The name of the directory of a run says how old it is, and this one is from now.
    let now = register_host::Host::now(&crate::real(&planted.fixture.code));
    let signing = format!("{}/signing", planted.fixture.register());
    fs::rename(format!("{signing}/1-2-3"), format!("{signing}/{now}-2-3")).unwrap();
    let run = |arguments: &[&str]| {
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.now = now;
        machine.without_locks = true;
        run_on(arguments, &mut machine)
    };
    let ran = run(&["repair"]);
    assert_eq!((ran.status, says(&ran, "leftovers")), (2, "none to remove"));
    let [remains, packing] = remains(&ran)[..] else {
        panic!("{}", ran.out)
    };
    let lock = format!(
        "cannot be packed while the file \"{}/gc.pid.lock\" is there",
        planted.store
    );
    assert!(packing.contains(&lock), "{packing}");
    let what = "1 temporary ref, 4 locks, 1 crash report, 4 unfinished files, 1 unfinished signature from the last hour";
    assert!(remains.starts_with(what), "{remains}");
    assert!(
        remains.ends_with("run 'gitregister repair --nothing-running'"),
        "{remains}"
    );
    let ran = run(&["repair", "--nothing-running"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    // A lock keeps the old ref from going. That is one thing and not two.
    leave(&planted.store, "packed-refs.lock");
    leave(&planted.store, "refs/register/tmp/1-2-3/ledger");
    let locked = run(&["repair"]);
    assert_eq!(
        (locked.status, locked.out.matches("  remains: ").count()),
        (2, 1),
        "{}",
        locked.out
    );
    run(&["repair", "--nothing-running"]);
    let removed = "removed 1 temporary ref, 5 locks, 1 crash report, 4 unfinished files, 1 unfinished signature";
    assert_eq!(says(&ran, "leftovers"), removed);
    assert_eq!(run(&["repair"]).out, NOTHING);
}

// REQ-INST-006: while another command has the lock, nothing is done. The wait ends.
#[test]
fn a_busy_register_is_left_alone() {
    let mut planted = Planted::new("sha1");
    half_done(&mut planted, 1);
    leave_everything(&planted.store);
    let before = planted.fixture.everything();
    let mut machine = Disturbed::new(&planted.fixture.code);
    machine.busy = usize::MAX;
    let ran = run_on(&["repair"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert_eq!(
        ran.err,
        "gitregister: another gitregister command is running; try again.\n"
    );
    assert_eq!((machine.locked, machine.pauses), (200, 199));
    drop(machine);
    assert!(planted.fixture.everything() == planted.fixture.and_the_sign(&before));

    // One that ends in time.
    let mut machine = Disturbed::new(&planted.fixture.code);
    machine.busy = 3;
    assert_eq!(run_on(&["repair"], &mut machine).status, 0);
    // The new commit of the ledger has the time of the clock.
    let time = git(&planted.store, &["log", "-1", "--format=%ct", LEDGER_REF]);
    assert_eq!(time.trim(), "1800000000");
}

// REQ-INST-006: the same as the text, for a program.
#[test]
fn json_has_every_step_and_what_remains() {
    let planted = Planted::new("sha1");
    session_commit(&planted.store, &manifest(&session(1), 1, TRANSCRIPT), b"x");
    let text = planted.fixture.run(&["repair"]);
    let ran = planted.fixture.run(&["repair", "--json"]);
    assert_eq!((ran.status, &ran.err), (2, &text.err));
    let json = ran.json();
    assert!(
        json.get("error")
            .unwrap()
            .as_str()
            .unwrap()
            .starts_with("1 thing remains")
    );
    let steps = json.get("steps").unwrap().as_array().unwrap();
    let member = |of: &Json, name: &str| of.get(name).unwrap().as_str().unwrap().to_string();
    let names: Vec<String> = steps.iter().map(|step| member(step, "step")).collect();
    assert_eq!(
        names,
        [
            "leftovers",
            "captures",
            "caches",
            "sessions",
            "events",
            "packing"
        ]
    );
    for step in steps {
        let remaining = step.get("remaining").unwrap().as_array().unwrap();
        let count = usize::from(member(step, "step") == "sessions");
        assert_eq!(remaining.len(), count);
        for one in remaining {
            let line = format!(
                "  remains: {}; {}\n",
                member(one, "what"),
                member(one, "advice")
            );
            assert!(text.out.contains(&line), "{line}{}", text.out);
        }
    }
    let ran = Planted::new("sha1").fixture.run(&["repair", "--json"]);
    assert_eq!((ran.status, ran.json().get("error")), (0, None));
}

/// What a repair has to leave behind however often it was stopped: every ref, the records, the files outside of the objects,
/// and which objects there are.
fn left(fixture: &Fixture) -> (String, BTreeMap<PathBuf, Vec<u8>>, Vec<String>) {
    let store = fixture.store();
    let mut files = everything(&fixture.register());
    // Git names a pack by its content, which can be in another order. A ref can be in a file of its own or in the one of
    // all refs, and Git says below which refs there are.
    for one in ["objects", "refs", "packed-refs", "info/refs"] {
        files.retain(|path, _| !path.starts_with(format!("{store}/{one}")));
    }
    let args = ["cat-file", "--batch-all-objects", "--batch-check"];
    let objects = git(&store, &args);
    let mut objects: Vec<String> = objects.lines().map(str::to_string).collect();
    objects.sort();
    (fixture.refs(), files, objects)
}

/// Stops a repair of what is in the register now at some of its calls, and lets another one follow. `is_tried` gets the number of a
/// call, and that of the `git gc`.
fn stop_everywhere(
    fixture: &Fixture,
    arguments: &[&str],
    status: u8,
    is_tried: impl Fn(usize, Option<usize>) -> bool,
) {
    let register = fixture.register();
    let start = fixture.dir.at("start");
    copy(&register, &start);
    let mut machine = Disturbed::new(&fixture.code);
    let ran = run_on(arguments, &mut machine);
    assert_eq!(ran.status, status, "{}", ran.out);
    let undisturbed = ran.out;
    let (calls, with_input) = (machine.calls, machine.with_input.clone());
    // What ends after any other call has the disk of what ends after the call before it.
    let changes = std::mem::take(&mut machine.changes);
    let commands = std::mem::take(&mut machine.git);
    let gc = commands.iter().position(|command| command.contains(" gc "));
    let gc = gc.map(|number| machine.of_git[number]);
    drop(machine);
    let expected = left(fixture);
    let every = |fault| (1..=calls).map(move |at| (at, fault));
    let within = with_input.iter().map(|at| (*at, Fault::EndsWithin));
    let faults = every(Fault::Fails)
        .chain(every(Fault::EndsAfter).filter(|(at, _)| changes.contains(at)))
        .chain(within);
    let mut seen = BTreeSet::new();
    for (at, fault) in faults.filter(|(at, _)| is_tried(*at, gc)) {
        copy(&start, &register);
        let mut machine = Disturbed::new(&fixture.code);
        machine.fault = Some((at, fault));
        let ended = run_on(arguments, &mut machine);
        assert!([0, 2].contains(&ended.status));
        // What fails while nobody waits is done again with the lock, so then nothing is different.
        let is_hidden = machine.failed_git && ended.status == 0 && ended.out != undisturbed;
        assert!(!is_hidden, "{fault:?} at {at} of {calls}: {}", ended.out);
        drop(machine);
        // Most calls only read. What follows depends on the disk alone, so each state of it is tried once.
        let mut state = everything(&register);
        // Git writes down when it saw an object that nothing reaches.
        state.retain(|path, _| path.extension().is_none_or(|end| end != "mtimes"));
        if !seen.insert(state) {
            continue;
        }
        let mut machine = Disturbed::new(&fixture.code);
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, status, "{fault:?} at {at}: {}", ran.out);
        let now = left(fixture);
        assert_eq!(
            now.0, expected.0,
            "{fault:?} at {at} of {calls}: {}",
            ran.out
        );
        assert!(
            now.1 == expected.1,
            "{fault:?} at {at} of {calls}: {}",
            ran.out
        );
        // A `fast-import` that got half of its input can leave an object that nothing needs. None is missing.
        let is_there = |object: &String| now.2.binary_search(object).is_ok();
        assert!(
            expected.2.iter().all(is_there),
            "{fault:?} at {at} of {calls}"
        );
        let counted = git(fixture.store(), &["count-objects"]);
        assert!(
            counted.starts_with("0 objects"),
            "{fault:?} at {at}: {counted}"
        );
    }
    assert!(seen.len() > 1);
}

/// A register in which there is something to do for every step.
fn in_disorder(format: &str) -> Planted {
    let mut planted = Planted::new(format);
    half_done(&mut planted, 1);
    leave_everything(&planted.store);
    let state = format!("{}/state", planted.fixture.register());
    write(&format!("{state}/verified"), b"garbage");
    let captured = format!("{state}/captured/{}", session(5).id().as_str());
    write(&captured, b"garbage");
    planted
}

// REQ-STORE-007, REQ-INST-006: stopped at every call, with every leftover, a capture without its entry and caches that cannot
// be read. The next one leaves what an undisturbed one leaves.
#[test]
fn a_repair_that_ends_anywhere_is_finished_by_the_next_one() {
    let planted = in_disorder("sha1");
    stop_everywhere(&planted.fixture, &["repair"], 0, |_, _| true);
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D101: the same with what only a person can have removed, with the other half of a capture,
// and with refs that are not gitregister's. Those are there after each cut, and because of the one in the way it ends with 2.
#[test]
fn a_repair_on_the_word_of_a_person_that_ends_anywhere_is_finished_by_the_next_one() {
    let planted = in_disorder("sha256");
    leave(&planted.store, GC_LOCK);
    let name = session_ref(session(2).id().as_str()).unwrap();
    fs::remove_file(format!("{}/{name}", planted.store)).unwrap();
    let blob = plant::object(&planted.store, "blob", b"x");
    let in_the_way = format!("{name}/x");
    let of_others = [
        "refs/register/tmp/a/b",
        "refs/register/ledgers",
        &in_the_way,
    ];
    for name in of_others {
        plant::point(&planted.store, name, &blob);
    }
    let those_of_others = |refs: String| {
        let is_one = |line: &&str| of_others.iter().any(|name| line.ends_with(name));
        refs.lines()
            .filter(is_one)
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let before = those_of_others(planted.fixture.refs());
    assert_eq!(before.len(), 3);
    let arguments = ["repair", "--nothing-running"];
    // Each state is compared with the undisturbed one, refs and all.
    stop_everywhere(&planted.fixture, &arguments, 2, |_, _| true);
    assert_eq!(those_of_others(planted.fixture.refs()), before);
}

/// Adds this many single objects that nothing reaches.
fn add_loose(fixture: &Fixture, count: usize) {
    let store = fixture.store();
    let pack = fixture.dir.at("many.pack");
    let blobs: String = (0..count)
        .map(|n| format!("blob\ndata <<E\nnumber {n}\nE\n"))
        .collect();
    let other = fixture.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git_with(&other, &["fast-import", "--quiet"], blobs.as_bytes());
    let packs = fs::read_dir(format!("{other}/objects/pack")).unwrap();
    let mut paths = packs.map(|entry| entry.unwrap().path());
    let made = paths.find(|path| path.extension().is_some_and(|end| end == "pack"));
    fs::copy(made.unwrap(), &pack).unwrap();
    git_with(&store, &["unpack-objects", "-q"], &fs::read(&pack).unwrap());
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D30: 10,000 single objects, stopped before and after the packing. The calls before
// it do the same as without the objects, which another test shows, and those after it change no file. A Git that is killed within it has a test of its own.
#[test]
fn a_repair_of_many_single_objects_that_ends_anywhere_is_finished_by_the_next_one() {
    let planted = Planted::new("sha1");
    add_loose(&planted.fixture, 10_000);
    stop_everywhere(&planted.fixture, &["repair"], 0, |at, gc| Some(at) == gc);
    let ran = planted.verify();
    assert_eq!(ran.status, 0, "{}", ran.out);
}

/// Kills a program with those that it started, which are all in its group, and waits until the last one is gone. This Git
/// has no lock of the store (DECISIONS D31), so nothing else would wait for them. One signal is not enough: on macOS it
/// misses a program that is just being started, which then goes on with the work.
fn kill_all(mut first: std::process::Child) {
    let group = format!("-{}", first.id());
    let is_there = || {
        let status = crate::running::kill("KILL", &group).status();
        status.unwrap().success()
    };
    is_there();
    first.wait().unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while is_there() {
        assert!(std::time::Instant::now() < end, "a program does not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether a killed `git gc` left what only the word of a person puts right: the file that it makes first, or a pack without its
/// index beside a `gc.pid`, which is as young as the kill.
fn needs_a_person(store: &str) -> bool {
    let has = |name: &str| fs::exists(format!("{store}/{name}")).unwrap();
    let packs = fs::read_dir(format!("{store}/objects/pack")).unwrap();
    let mut packs = packs.map(|entry| entry.unwrap().path());
    let is_odd = |path: PathBuf| {
        let name = path.file_name().unwrap().to_str().unwrap();
        name.starts_with("pack-") && name.ends_with(".pack") && !path.with_extension("idx").exists()
    };
    has(GC_LOCK) || (has("gc.pid") && packs.any(is_odd))
}

// REQ-STORE-007, DECISIONS D31, D80 and D89: a Git that was killed while it packed, at different times. The next repair
// finishes it, but for two moments: nobody can tell there that the `gc` is not at work any more. Then it names what is there,
// and a person says it.
#[test]
fn a_gc_that_was_killed_is_made_good() {
    let planted = Planted::new("sha1");
    add_loose(&planted.fixture, 2_000);
    let refs = planted.fixture.refs();
    let objects = left(&planted.fixture).2;
    let (register, start) = (planted.fixture.register(), planted.fixture.dir.at("start"));
    copy(&register, &start);
    for pause in [0, 5, 10, 20, 40, 80, 160] {
        copy(&start, &register);
        let gc = std::process::Command::new("git")
            .envs([crate::support::ceiling()])
            .args(["-C", &planted.store, "-c", "rerere.enabled=false"])
            .args(["-c", "gc.writeCommitGraph=false", "gc", "--quiet"])
            .process_group(0)
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(pause));
        kill_all(gc);
        // The files have the time of the system.
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&planted.fixture.code);
            machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
            run_on(arguments, &mut machine)
        };
        let is_open = needs_a_person(&planted.store);
        let mut ran = run(&["repair"]);
        assert_eq!(ran.status, 2 * u8::from(is_open), "{pause}: {}", ran.out);
        if is_open {
            let named = remains(&ran).join("\n");
            assert!(named.contains("gc.pid"), "{}", ran.out);
            assert!(named.contains("repair --nothing-running"), "{}", ran.out);
            // The file of a process that has ended is taken over by Git.
            ran = run(&["repair", "--nothing-running"]);
        }
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(planted.fixture.refs(), refs);
        assert_eq!(left(&planted.fixture).2, objects);
        assert_eq!(planted.verify().status, 0);
    }
}

/// Packs everything and takes the index of the pack away. Gives the path of the pack.
fn lose_index(planted: &Planted) -> String {
    git(&planted.store, &["repack", "-a", "-d", "-q"]);
    let entries = fs::read_dir(format!("{}/objects/pack", planted.store)).unwrap();
    let paths: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
    let index = paths.iter().find(|path| path.extension().unwrap() == "idx");
    fs::remove_file(index.unwrap()).unwrap();
    index
        .unwrap()
        .with_extension("pack")
        .to_str()
        .unwrap()
        .to_string()
}

// REQ-STORE-007, REQ-INST-006, DECISIONS D90: Git cannot make the index of a good pack, because memory or disk is short. Every
// ref needs what is in it, so the word of a person does not take it away. What Git said is told, and the next one has it all.
#[test]
fn a_pack_that_the_refs_need_stays_whatever_git_says_of_it() {
    let planted = Planted::new("sha1");
    let (refs, objects) = (planted.fixture.refs(), left(&planted.fixture).2);
    let pack = lose_index(&planted);
    let bytes = fs::read(&pack).unwrap();
    for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
        let mut machine = Disturbed::new(&planted.fixture.code);
        let long = "x".repeat(5_000);
        let refusal = register_host::Output {
            status: 128,
            stdout: Vec::new(),
            stderr: format!("error: x\nfatal: Out of memory, malloc failed {long}\n").into_bytes(),
        };
        machine.answers = Some(("index-pack", refusal));
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let packs = machine.git.iter().filter(|git| git.contains(" gc "));
        assert_eq!(packs.count(), 0);
        let named = remains(&ran).join("\n");
        let in_store = pack.rsplit_once("/objects/").unwrap().1;
        for word in [
            in_store,
            "Out of memory, malloc failed xxx",
            "again, which then says what is lost, if anything is",
        ] {
            assert!(named.contains(word), "{word}: {}", ran.out);
        }
        assert!(!named.contains(&"x".repeat(1_024)), "it is cut");
        assert_eq!(fs::read(&pack).unwrap(), bytes);
    }
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    assert_eq!(
        (planted.fixture.refs(), left(&planted.fixture).2),
        (refs, objects)
    );
    assert_eq!(planted.verify().status, 0);
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D90: a pack that is damaged and that no ref needs, on the word of a person alone.
#[test]
fn a_damaged_pack_that_no_ref_needs_goes_on_the_word_of_a_person() {
    let planted = Planted::new("sha1");
    let pack = format!(
        "{}/objects/pack/pack-{}.pack",
        planted.store,
        "1".repeat(40)
    );
    write(&pack, b"PACK, and no more of it");
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!(ran.status, 2);
    let in_store = pack.rsplit_once("/objects/").unwrap().1;
    let named = remains(&ran).join("\n");
    assert!(named.contains(in_store), "{}", ran.out);
    // Git writes to the store with the lock in its hands, and its reason comes back all the same.
    let start = "Git cannot make one, because of: ";
    let said = named.split(start).nth(1).unwrap_or_default();
    assert!(
        said.starts_with("pack ") || said.contains("EOF"),
        "{}",
        ran.out
    );
    repairs(&planted.fixture, &["repair", "--nothing-running"]);
    assert!(!fs::exists(&pack).unwrap());
    assert_eq!(planted.verify().status, 0);
}

/// The same, and each object of the pack is there as a single one too.
fn lose_index_beside_copies(planted: &Planted) -> String {
    let pack = lose_index(planted);
    let bytes = fs::read(&pack).unwrap();
    fs::remove_file(&pack).unwrap();
    git_with(&planted.store, &["unpack-objects", "-q"], &bytes);
    fs::write(&pack, bytes).unwrap();
    pack
}

/// The file of a single object.
fn single(planted: &Planted, name: &str) -> String {
    let id = git(&planted.store, &["rev-parse", name]);
    let (start, end) = id.trim_end().split_at(2);
    format!("{}/objects/{start}/{end}", planted.store)
}

/// The file of the transcript of the first session, as a single object.
fn single_transcript(planted: &Planted) -> String {
    let name = session_ref(session(1).id().as_str()).unwrap();
    let inside = git(&planted.store, &["ls-tree", "-r", &name]);
    let line = inside.lines().find(|line| line.ends_with("/transcript"));
    single(planted, line.unwrap().split_whitespace().nth(2).unwrap())
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96: a damaged single copy of an object makes Git refuse a good pack. The pack gets its
// index, and the register is whole again.
#[test]
fn a_damaged_single_copy_costs_no_pack() {
    for program in gits() {
        for (content, arguments) in [
            (&b""[..], &["repair"][..]),
            (b"garbage", &["repair"]),
            (b"", &["repair", "--nothing-running"]),
        ] {
            let planted = Planted::new("sha1");
            let pack = lose_index_beside_copies(&planted);
            let copy = single_transcript(&planted);
            fs::remove_file(&copy).unwrap();
            fs::write(&copy, content).unwrap();
            assert_ne!(planted.verify().status, 0);

            let host = Counted::new(&planted.fixture, &program).host();
            let mut machine = Disturbed::on(host);
            let ran = run_on(arguments, &mut machine);
            // D102: the zero-byte case goes as a leftover before Git is asked.
            let done = if content.is_empty() {
                "removed 1 unfinished file; made the index of 1 pack that had none"
            } else {
                "removed 1 damaged file; made the index of 1 pack that had none"
            };
            assert_eq!(says(&ran, "leftovers"), done, "{}", ran.out);
            assert_eq!(says(&ran, "sessions"), "all valid", "{}", ran.out);
            assert_eq!(ran.status, 0, "{}", ran.out);
            assert!(!fs::exists(&copy).unwrap());
            assert!(
                !fs::exists(&pack).unwrap() || fs::exists(pack.replace(".pack", ".idx")).unwrap()
            );
            assert_eq!(planted.verify().status, 0);
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D80: what seems to be missing can be in a pack that waits for its index. So nothing is
// called missing, nobody is told to remove a ref, no event is tried in vain, and it is said until when the pack waits at most.
#[test]
fn beside_a_pack_that_waits_nothing_is_called_missing() {
    let ledger_tree = format!("{LEDGER_REF}^{{tree}}");
    let one = session_ref(session(1).id().as_str()).unwrap();
    let session_tree = format!("{one}^{{tree}}");
    let other = Fixture::with_store("sha1");
    other.imported(EXAMPLE);
    let own = fs::read(other.state_file()).unwrap();
    for (file, how_long) in [("gc.pid", "12 hours"), (GC_LOCK, "until")] {
        for gone in [None, Some(&ledger_tree), Some(&session_tree)] {
            let planted = Planted::new("sha1");
            let objects = left(&planted.fixture).2;
            let pack = match gone {
                None => lose_index(&planted),
                Some(gone) => {
                    let pack = lose_index_beside_copies(&planted);
                    fs::remove_file(single(&planted, gone)).unwrap();
                    pack
                }
            };
            // A cache about a session that no ref names, and an event that failed.
            let state = format!("{}/state", planted.fixture.register());
            let cache = format!("{state}/captured/{}", session(5).id().as_str());
            write(&cache, &own);
            let verified = format!("{state}/verified");
            let head = planted.head.as_str();
            let content = format!(r#"{{"commit":"{head}","t":"verified","v":1}}"#);
            write(&verified, content.as_bytes());
            let gc = format!("{}/{file}", planted.store);
            write(&gc, b"1 another-machine");
            let event = name(1);
            let aside = format!("{}/events/failed/{event}", planted.fixture.register());
            write(&aside, b"{}");
            let run = |arguments: &[&str]| {
                let mut machine = Disturbed::new(&planted.fixture.code);
                machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
                machine.drains = true;
                run_on(arguments, &mut machine)
            };
            let ran = run(&["repair"]);
            assert_eq!(
                (ran.status, says(&ran, "packing")),
                (2, "not done, because a pack has no index")
            );
            let all = format!("{}{}", ran.out, ran.err);
            for word in ["missing", "update-ref", "from a copy", "damaged", "verify"] {
                assert!(!all.contains(word), "{file} {gone:?} {word}: {all}");
            }
            let [waits] = remains(&ran)[..] else {
                panic!("{all}")
            };
            let in_store = pack.rsplit_once("/objects/").unwrap().1;
            for word in [in_store, &gc, how_long, "repair --nothing-running"] {
                assert!(waits.contains(word), "{word}: {waits}");
            }
            let sessions = match gone {
                None => {
                    "none is known to be wrong; 2 sessions cannot be read while a pack has no index"
                }
                Some(gone) if *gone == ledger_tree => "all valid",
                Some(_) => {
                    "none is known to be wrong; 1 session cannot be read while a pack has no index"
                }
            };
            assert_eq!(says(&ran, "sessions"), sessions, "{all}");
            assert!(fs::exists(&aside).unwrap(), "{all}");
            // Whether these are of any use nobody can tell yet.
            assert!(fs::exists(&verified).unwrap(), "{all}");
            assert_eq!(fs::exists(&cache).unwrap(), gone != Some(&session_tree));

            fs::remove_file(&aside).unwrap();
            fs::remove_file(&gc).unwrap();
            let ran = run(&["repair"]);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
            assert_eq!(left(&planted.fixture).2, objects);
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96: that Git refuses a pack is no proof that the pack is bad, and what is not found can
// be in it. So nothing is called missing and nobody is told to remove a ref, on nobody's word. Who moves the pack out of the
// store hears what is missing, and who gets a good one has everything again.
#[test]
fn beside_a_pack_that_git_refused_nothing_is_called_missing() {
    let name = session_ref(session(1).id().as_str()).unwrap();
    let session_tree = format!("{name}^{{tree}}");
    for program in gits() {
        for gone in [None, Some(&session_tree)] {
            let planted = Planted::new("sha1");
            let refs = planted.fixture.refs();
            let pack = match gone {
                None => lose_index(&planted),
                Some(gone) => {
                    let pack = lose_index_beside_copies(&planted);
                    fs::remove_file(single(&planted, gone)).unwrap();
                    pack
                }
            };
            let good = fs::read(&pack).unwrap();
            let mut bad = good.clone();
            *bad.last_mut().unwrap() ^= 1;
            fs::remove_file(&pack).unwrap();
            fs::write(&pack, &bad).unwrap();
            let run = |arguments: &[&str]| {
                let host = Counted::new(&planted.fixture, &program).host();
                run_on(arguments, &mut Disturbed::on(host))
            };
            let in_store = pack.rsplit_once("/objects/").unwrap().1;
            for arguments in [
                &["repair"][..],
                &["repair", "--nothing-running"],
                &["repair", "--json"],
                &["repair", "--nothing-running", "--json"],
            ] {
                let ran = run(arguments);
                let all = format!("{}{}", ran.out, ran.err);
                assert_eq!(ran.status, 2, "{all}");
                for word in ["missing", "update-ref", "from a copy", "verify"] {
                    assert!(!all.contains(word), "{arguments:?} {word}: {all}");
                }
                let sessions = match gone {
                    None => 2,
                    Some(_) => 1,
                };
                for words in [
                    in_store,
                    "Git cannot make one, because of: ",
                    "what is not found can be in that pack",
                    "if you know that the pack is bad, move ",
                    &pack,
                    " out of the store before anything else runs in it, keep it, and run 'gitregister repair' again, which then says what is lost, if anything is",
                    "not done, because a pack has no index",
                    &format!("none is known to be wrong; {sessions} session"),
                ] {
                    assert!(all.contains(words), "{arguments:?} {words}: {all}");
                }
                assert!(!all.contains("(what it said is not known)"), "{all}");
                let is_alone = arguments.contains(&"--nothing-running");
                let stays = "the pack stays, because the register cannot be read whole without it";
                assert_eq!(all.contains(stays), is_alone, "{all}");
                assert!(!all.contains("for-each-ref"), "{all}");
                assert_eq!(fs::read(&pack).unwrap(), bad);
            }
            let ran = planted.fixture.run(&["doctor"]);
            assert!(ran.out.contains(&pack), "{}", ran.out);

            fs::remove_file(&pack).unwrap();
            for arguments in [&["repair"][..], &["repair", "--json"]] {
                let ran = run(arguments);
                assert_eq!(ran.status, 2, "{}", ran.out);
                let command = format!("update-ref --no-deref -d {name}'");
                for words in [&command, "missing", "objects are missing"] {
                    assert!(ran.out.contains(words), "{words}: {}", ran.out);
                }
                let is_ledger_lost = ran.out.contains("get it back from a copy of the register");
                assert_eq!(is_ledger_lost, gone.is_none(), "{}", ran.out);
            }
            fs::write(&pack, &good).unwrap();
            let ran = run(&["repair"]);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
            assert_eq!(planted.fixture.refs(), refs);
            assert_eq!(planted.verify().status, 0);
        }
    }
}

// REQ-INST-006, DECISIONS D96 and D101: the same for a ref of a session whose object is there and of the wrong kind, and for one of others
// that leads into the pack. What everything can be read of has its command beside the pack too: nothing of it can be in there.
#[test]
fn beside_a_pack_without_an_index_no_ref_is_to_be_removed() {
    let planted = Planted::new("sha1");
    let blob = plant::object(&planted.store, "blob", b"x");
    let wrong = session_ref(session(5).id().as_str()).unwrap();
    let (whole, lost) = ("refs/register/sessions/cd", "refs/register/sessions/ce");
    let nothing = "2".repeat(40);
    for name in [&wrong, whole] {
        plant::point(&planted.store, name, &blob);
    }
    write(
        &format!("{}/{lost}", planted.store),
        format!("{nothing}\n").as_bytes(),
    );
    // Something is not found, so the pack stays on the word of a person too.
    let one = session_ref(session(1).id().as_str()).unwrap();
    fs::remove_file(single(&planted, &format!("{one}^{{tree}}"))).unwrap();
    let pack = refused_pack(&planted);
    // Git refuses the pack, then it waits for the end of a `git gc`, and then it is gone.
    let gc = format!("{}/gc.pid", planted.store);
    for (has_pack, waits) in [(true, false), (true, true), (false, false)] {
        if waits {
            write(&gc, b"1 another-machine");
        } else if !has_pack {
            fs::remove_file(&pack).unwrap();
            fs::remove_file(&gc).unwrap();
        }
        for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
            let mut machine = Disturbed::new(&planted.fixture.code);
            machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
            let ran = run_on(arguments, &mut machine);
            assert_eq!(ran.status, 2, "{}", ran.out);
            let of_session = format!("update-ref --no-deref -d {wrong}'");
            let of_others = |name, id| format!("update-ref --no-deref -d '{name}' {id}; ");
            for (name, command, waits) in [
                (&wrong[..], of_session, has_pack),
                (whole, of_others(whole, &blob), false),
                (lost, of_others(lost, &nothing), has_pack),
            ] {
                let left = remains(&ran);
                let line = left.iter().find(|line| line.starts_with(name)).unwrap();
                assert_eq!(line.contains(&command), !waits, "{line}");
                let first = "; see first what is said about the pack that has no index";
                assert_eq!(line.ends_with(first), waits, "{line}");
            }
            if has_pack {
                assert_eq!(ran.out.matches("update-ref").count(), 1, "{}", ran.out);
            }
            assert_eq!(fs::exists(&pack).unwrap(), has_pack);
        }
    }
}

/// Puts a pack without an index into the store that Git refuses, and gives its path.
fn refused_pack(planted: &Planted) -> String {
    let name = format!("pack-{}.pack", "1".repeat(40));
    let pack = format!("{}/objects/pack/{name}", planted.store);
    write(&pack, b"PACK, and no more of it");
    pack
}

// REQ-INST-006, DECISIONS D96: the register is whole, and something else in the store leads to nothing or cannot be read. That may
// be in the pack too, so the pack stays. It is said that no ref of the register is the reason, and the ref is named, without a
// command, also one that keeps something of a remote. `verify` would find nothing.
#[test]
fn a_refused_pack_that_only_others_need_is_not_put_on_the_register() {
    let nothing = "2".repeat(40);
    for program in gits() {
        for (name, content, said) in [
            (
                "refs/heads/mine",
                &nothing[..],
                "refs/heads/mine leads to an object that is missing or damaged",
            ),
            (
                "refs/heads/mine",
                "garbage",
                "refs/heads/mine holds no object ID",
            ),
            (
                "refs/register/remotes/origin/ledger",
                &nothing,
                "refs/register/remotes/origin/ledger leads to an object that is missing or damaged",
            ),
            (
                "HEAD",
                &nothing,
                "the HEAD of the store leads to an object that is missing or damaged",
            ),
        ] {
            let planted = Planted::new("sha1");
            let file = format!("{}/{name}", planted.store);
            write(&file, format!("{content}\n").as_bytes());
            let pack = refused_pack(&planted);
            let run = |arguments: &[&str]| {
                let host = Counted::new(&planted.fixture, &program).host();
                run_on(arguments, &mut Disturbed::on(host))
            };
            let ran = run(&["repair", "--nothing-running"]);
            assert_eq!((ran.status, says(&ran, "sessions")), (2, "all valid"));
            let left = remains(&ran);
            let refused = left[0];
            assert_eq!(left.len(), 2, "{}", ran.out);
            assert!(left[1].starts_with(said), "{}", left[1]);
            let first = "; see first what is said about the pack that has no index";
            assert!(left[1].ends_with(first), "{}", left[1]);
            let packing = "not done, because a pack has no index";
            assert_eq!(says(&ran, "packing"), packing);
            for words in [
                "; the pack stays, because a ref of the store that is neither the ledger nor a session of the register, or its `HEAD`, cannot be read whole without it",
                "what is not found can be in that pack",
                &format!(
                    "; if you know that the pack is bad, move {pack:?} out of the store before anything else runs in it, keep it, and run"
                ),
            ] {
                assert!(refused.contains(words), "{name} {words}: {refused}");
            }
            // The next one says of these refs, too, what is lost.
            let end = " repair' again, which then says what is lost, if anything is; no purge reaches it there: if you put it back after one, run that purge again";
            assert!(refused.ends_with(end), "{name}: {refused}");
            let json = run(&["repair", "--nothing-running", "--json"]);
            let steps = json.json();
            let steps = steps.get("steps").unwrap().as_array().unwrap();
            let left = steps[0].get("remaining").unwrap().as_array().unwrap();
            let member = |name: &str| left[0].get(name).unwrap().as_str().unwrap().to_string();
            assert_eq!(
                (
                    json.status,
                    format!("{}; {}", member("what"), member("advice"))
                ),
                (2, refused.to_string())
            );
            for ran in [&ran, &json] {
                let all = format!("{}{}", ran.out, ran.err);
                for word in [
                    "update-ref",
                    "verify",
                    "for-each-ref",
                    "the register cannot",
                ] {
                    assert!(!all.contains(word), "{name} {word}: {all}");
                }
            }
            assert!(fs::exists(&pack).unwrap());
            assert_eq!(planted.verify().status, 0, "{name}");
        }
    }
}

// REQ-INST-006, DECISIONS D96 and D101: the ref is named there itself, also when its commit is only in the pack that Git refused.
#[test]
fn a_ref_is_named_beside_a_pack_that_has_its_commit() {
    for program in gits() {
        for name in [
            "refs/heads/mine",
            "refs/register/remotes/origin/ledger",
            "HEAD",
        ] {
            let planted = Planted::new("sha1");
            let store = &planted.store;
            // A commit whose objects are in a pack alone, of which Git cannot make the index.
            let files = [file("only/here", "text of nobody else\n")];
            let commit = plant::commit(store, &files);
            let of = commit.as_str();
            let args = ["rev-list", "--objects", "--no-object-names", of];
            let objects = git(store, &args);
            let start = format!("{store}/objects/pack/pack");
            git_with(store, &["pack-objects", "-q", &start], objects.as_bytes());
            for id in objects.lines() {
                fs::remove_file(file_of(store, id)).unwrap();
            }
            for entry in fs::read_dir(format!("{store}/objects/pack")).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().unwrap() != "pack" {
                    fs::remove_file(path).unwrap();
                }
            }
            // Another one that is whole and has its index.
            plant::pack(store, &plant::object(store, "blob", b"packed"));
            write(&format!("{store}/{name}"), format!("{of}\n").as_bytes());

            let host = Counted::new(&planted.fixture, &program);
            for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
                let mut machine = Disturbed::on(host.host());
                let refusal = register_host::Output {
                    status: 128,
                    stdout: Vec::new(),
                    stderr: b"fatal: Out of memory, malloc failed\n".to_vec(),
                };
                machine.answers = Some(("index-pack", refusal));
                let ran = run_on(arguments, &mut machine);
                assert_eq!(ran.status, 2, "{name}: {}", ran.out);
                let start = match name {
                    "HEAD" => "the HEAD of the store leads to an object",
                    _ => name,
                };
                let left = remains(&ran);
                let line = left.iter().find(|line| line.starts_with(start)).unwrap();
                let first = "; see first what is said about the pack that has no index";
                assert!(line.ends_with(first), "{line}");
                // That the same Git says nothing of the other packs either is no second thing to do.
                assert_eq!(left.len(), 2, "{}", ran.out);
                for word in ["update-ref", "symbolic-ref", "for-each-ref"] {
                    assert!(!ran.out.contains(word), "{}", ran.out);
                }
            }
        }
    }
}

// REQ-INST-006, DECISIONS D96: nothing needs the pack, and it could not be removed. Then nobody is told that something needs it.
#[test]
fn a_refused_pack_that_cannot_be_removed_is_needed_by_nobody() {
    let planted = Planted::new("sha1");
    let pack = refused_pack(&planted);
    let mut machine = Disturbed::new(&planted.fixture.code);
    machine.keeps = Some(".pack");
    let ran = run_on(&["repair", "--nothing-running"], &mut machine);
    assert_eq!(ran.status, 2, "{}", ran.out);
    assert!(fs::exists(&pack).unwrap());
    let left = remains(&ran);
    assert!(left[0].contains("and Git cannot make one"), "{}", ran.out);
    assert!(left[0].contains("; the pack stays; "), "{}", ran.out);
    assert!(!ran.out.contains("whole without it"), "{}", ran.out);
    let problem = "not all of the store could be tidied";
    assert!(
        left.iter().any(|line| line.starts_with(problem)),
        "{}",
        ran.out
    );
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D80 and D96: that Git could not be asked says as little about what is in the pack.
#[test]
fn beside_a_pack_that_git_was_not_asked_about_nothing_is_called_missing() {
    let planted = Planted::new("sha1");
    let pack = lose_index(&planted);
    for arguments in [&["repair"][..], &["repair", "--nothing-running"]] {
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.refuses = Some("index-pack");
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, 2, "{}", ran.out);
        for word in ["missing", "update-ref", "from a copy"] {
            assert!(!ran.out.contains(word), "{word}: {}", ran.out);
        }
        let sessions =
            "none is known to be wrong; 2 sessions cannot be read while a pack has no index";
        assert_eq!(says(&ran, "sessions"), sessions);
        let asked = "it was not found out whether Git can make one";
        assert!(ran.out.contains(asked), "{}", ran.out);
        assert!(fs::exists(&pack).unwrap());
    }
}

// REQ-INST-006, DECISIONS D80: every object has a single copy too, so the register is whole beside a pack that waits. The pack
// keeps the store from being packed, and one line about it is enough.
#[test]
fn a_pack_that_waits_is_named_once() {
    for file in ["gc.pid", GC_LOCK] {
        let planted = Planted::new("sha1");
        let pack = lose_index_beside_copies(&planted);
        write(&format!("{}/{file}", planted.store), b"1 another-machine");
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
        let ran = run_on(&["repair"], &mut machine);
        assert_eq!((ran.status, says(&ran, "sessions")), (2, "all valid"));
        let packing = "not done, because a pack has no index";
        assert_eq!(says(&ran, "packing"), packing);
        let [waits] = remains(&ran)[..] else {
            panic!("{file}: {}", ran.out)
        };
        let in_store = pack.rsplit_once("/objects/").unwrap().1;
        assert!(waits.contains(in_store) && waits.contains(file), "{waits}");
    }
}

// REQ-INST-006, DECISIONS D30: packs are put together, and one is as few as it gets.
#[test]
fn a_store_with_two_packs_is_packed_once() {
    let planted = Planted::new("sha1");
    git(&planted.store, &["repack", "-dq"]);
    let files = session_files(&manifest(&session(3), 3, TRANSCRIPT), TRANSCRIPT);
    let head = plant::commit(&planted.store, &files);
    plant::point(&planted.store, "refs/register/other", head.as_str());
    git(&planted.store, &["repack", "-dq"]);
    let ran = repairs(&planted.fixture, &["repair"]);
    assert_eq!(says(&ran, "packing"), "packed 0 single objects and 2 packs");
}

// REQ-INST-006, ARCHITECTURE section 5.1, DECISIONS D76 and D89: the files of a killed `git gc`. Git takes a `gc.pid` over by
// itself, or refuses, and nobody of ours removes it, on nobody's word. It never gets past a `gc.pid.lock`: `repair` names that
// one, with and without locks, and removes it when a person says that nothing is running.
#[test]
fn after_a_killed_gc_the_store_is_packed_again() {
    // As Git writes it. Of a process on another machine it cannot know whether it is alive, so it refuses for 12 hours.
    let pid = "1 another-machine";
    let part = "objects/pack/.tmp-7-pack-1.pack";
    for (path, content, has_locks) in [
        ("gc.pid", pid, true),
        ("gc.pid", pid, false),
        (GC_LOCK, "", true),
        (GC_LOCK, "", false),
    ] {
        let planted = Planted::new("sha1");
        let file = format!("{}/{path}", planted.store);
        write(&file, content.as_bytes());
        write(&format!("{}/{part}", planted.store), b"PACK");
        let gc = std::process::Command::new("git")
            .envs([crate::support::ceiling()])
            .args(["-C", &planted.store, "gc", "--quiet"])
            .output()
            .unwrap();
        assert!(!gc.status.success(), "{path} stops no gc");
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&planted.fixture.code);
            machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
            machine.without_locks = !has_locks;
            run_on(arguments, &mut machine)
        };
        let ran = run(&["repair"]);
        assert_eq!((ran.status, says(&ran, "packing")), (2, "not done"));
        let left = remains(&ran);
        match has_locks {
            true => assert_eq!(says(&ran, "leftovers"), "removed 1 unfinished file"),
            false => assert!(left[0].starts_with("1 unfinished file from"), "{}", ran.out),
        }
        let named = format!("cannot be packed while the file {file:?} is there");
        assert_eq!(left.len(), 1 + usize::from(!has_locks), "{}", ran.out);
        let said = left[left.len() - 1];
        assert!(said.contains(&named), "{}", ran.out);
        let is_person = said.ends_with("run 'gitregister repair --nothing-running'");
        assert_eq!(is_person, path == GC_LOCK, "{}", ran.out);
        assert_eq!(fs::read_to_string(&file).unwrap(), content);

        let ran = run(&["repair", "--nothing-running"]);
        if path == GC_LOCK {
            assert_eq!(ran.status, 0, "{}", ran.out);
            assert!(says(&ran, "leftovers").starts_with("removed 1 lock"));
        } else {
            assert_eq!((ran.status, says(&ran, "packing")), (2, "not done"));
            assert_eq!(remains(&ran).len(), 1, "{}", ran.out);
            assert!(remains(&ran)[0].contains(&named), "{}", ran.out);
            assert_eq!(fs::read_to_string(&file).unwrap(), content);
            // Older than 12 hours.
            let old = SystemTime::now() - Duration::from_secs(13 * 3_600);
            let opened = fs::File::options().write(true).open(&file).unwrap();
            opened.set_modified(old).unwrap();
            let ran = run(&["repair"]);
            assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
            if has_locks {
                assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
            } else {
                // The refused run has removed nothing else (D94), and without locks a plain one leaves what is young.
                assert_eq!((ran.status, remains(&ran).len()), (2, 1), "{}", ran.out);
                assert!(remains(&ran)[0].starts_with("1 unfinished file from"));
                let ran = run(&["repair", "--nothing-running"]);
                assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
                assert_eq!(says(&ran, "leftovers"), "removed 1 unfinished file");
            }
        }
        assert!(!fs::exists(&file).unwrap());
        assert!(!fs::exists(format!("{}/{part}", planted.store)).unwrap());
        assert_eq!(run(&["repair"]).out, NOTHING);
    }
}

// REQ-INST-006, ARCHITECTURE section 5.1: the store is packed, and the file of a `git gc` is all that is there. Git is asked
// all the same, so that it takes over the file of a process that has ended, and that the other one is named.
#[test]
fn a_file_of_a_gc_alone_is_not_passed_over() {
    let planted = Planted::new("sha1");
    repairs(&planted.fixture, &["repair"]);
    let file = |name: &str| format!("{}/{name}", planted.store);
    // It names no process.
    write(&file("gc.pid"), b"garbage");
    repairs(&planted.fixture, &["repair"]);
    assert!(!fs::exists(file("gc.pid")).unwrap());

    write(&file(GC_LOCK), b"");
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!((ran.status, says(&ran, "packing")), (2, "not done"));
    assert!(remains(&ran)[0].contains(&file(GC_LOCK)), "{}", ran.out);
    let ran = repairs(&planted.fixture, &["repair", "--nothing-running"]);
    assert_eq!(says(&ran, "leftovers"), "removed 1 lock");
    assert!(!fs::exists(file(GC_LOCK)).unwrap());

    // Where objects are missing nothing is packed, and it is named too.
    write(&file(GC_LOCK), b"");
    let missing = format!("{}\n", "1".repeat(40));
    fs::write(file(LEDGER_REF), missing).unwrap();
    let ran = planted.fixture.run(&["repair"]);
    assert!(says(&ran, "packing").starts_with("not done, because objects are missing"));
    let named = remains(&ran).join("\n");
    assert!(named.contains(&file(GC_LOCK)), "{}", ran.out);
}

// REQ-INST-006: a store in good order is only read. Not even an empty plan goes to it.
#[test]
fn a_store_in_good_order_is_only_read() {
    let planted = Planted::new("sha1");
    repairs(&planted.fixture, &["repair"]);
    let mut machine = Disturbed::new(&planted.fixture.code);
    assert_eq!(run_on(&["repair"], &mut machine).out, NOTHING);
    let writes = machine.git.iter().filter(|command| {
        ["fast-import", "update-ref", " gc "]
            .iter()
            .any(|word| command.contains(word))
    });
    assert_eq!(writes.count(), 0, "{:?}", machine.git);
    assert_eq!(machine.locked, 1, "no drain runs, so the lock is held once");
}

/// Three drains with an event, after which it is set aside.
fn set_aside(fixture: &Fixture) {
    for _ in 0..3 {
        fixture.drain_with(&mut Disturbed::new(&fixture.code));
    }
}

// REQ-INST-006, REQ-CAPTURE-008, ARCHITECTURE section 5.1: a session whose transcript is there again is captured, one whose
// transcript is still missing failed again and gets the tries of a new event, and what is no event stays.
#[test]
fn events_that_failed_are_tried_again() {
    let fixture = Fixture::with_store("sha1");
    let aside = format!("{}/events/failed", fixture.register());
    let (back, gone) = (claude(CLAUDE_ID), claude("gone"));
    let transcript = fixture.of_agent("p/s.jsonl");
    fixture.stop(1, &back, &transcript);
    fixture.stop(2, &gone, &fixture.of_agent("p/gone"));
    set_aside(&fixture);
    fixture.queue_bytes(&name(3), b"no event");
    fixture.drain_with(&mut Disturbed::new(&fixture.code));
    assert_eq!(fixture.names("events/failed"), [name(1), name(2), name(3)]);
    write(&format!("{aside}/notes.txt"), b"of a person");
    fs::create_dir(format!("{aside}/{}", name(9))).unwrap();
    fixture.place("p/s.jsonl", CLAUDE);

    let ran = fixture.run(&["repair"]);
    assert_eq!(
        says(&ran, "events"),
        "put back 3 events: 1 settled, 0 wait, 2 failed again; 2 files that are no event left"
    );
    let advice = format!(
        "2 events failed again; 'gitregister status' shows what failed last; when it is put right, run this again, and remove from {aside:?} what cannot be"
    );
    assert_eq!((ran.status, remains(&ran)), (2, vec![&*advice]));
    assert_eq!(fixture.stored(&back), [CLAUDE]);
    assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
    // The drain is the one that says what failed, and it has two tries left for that event.
    assert_eq!(fixture.queued(), [name(2)]);
    let failed = [name(3), name(9), "notes.txt".to_string()];
    assert_eq!(fixture.names("events/failed"), failed);
    let drain = || fixture.drain_with(&mut Disturbed::new(&fixture.code));
    drain();
    assert_eq!(fixture.queued(), [name(2)]);
    drain();
    assert!(fixture.queued().is_empty());

    // With the transcript of the other one, and without the file that is no event, nothing is left to say.
    fixture.place("p/gone", CLAUDE);
    fs::remove_file(format!("{aside}/{}", name(3))).unwrap();
    let ran = fixture.run(&["repair"]);
    assert!(
        says(&ran, "events").starts_with("put back 1 event: 1 settled, 0 wait, 0 failed again; "),
        "{}",
        ran.out
    );
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    fs::remove_file(format!("{aside}/notes.txt")).unwrap();
    let ran = fixture.run(&["repair"]);
    assert_eq!(
        says(&ran, "events"),
        "none had failed; 1 file that is no event left"
    );
}

// REQ-INST-006: an entry of the event in `tried` goes, those of others stay, and an event that is not handled now waits.
#[test]
fn an_event_that_is_put_back_begins_at_no_tries() {
    let fixture = Fixture::with_store("sha1");
    let register = fixture.register();
    let (tried, aside) = (
        format!("{register}/state/tried"),
        format!("{register}/events/failed/{}", name(1)),
    );
    let drain = || fixture.drain_with(&mut Disturbed::new(&fixture.code));
    let session = claude("gone");
    for number in [1, 2] {
        fixture.stop(number, &session, &fixture.of_agent("p/gone"));
    }
    drain();
    drain();
    fs::create_dir_all(format!("{register}/events/failed")).unwrap();
    fs::rename(format!("{register}/events/{}", name(1)), &aside).unwrap();
    let count = |number: u64, count: u64| format!("\"{}\":{count}", name(number));
    let says_tried = || fs::read_to_string(&tried).unwrap();
    assert!(says_tried().contains(&count(1, 2)) && says_tried().contains(&count(2, 2)));
    // The file can be a long one.
    let others: String = (3..103).map(|one| format!(",{}", count(one, 1))).collect();
    let two = count(2, 2);
    write(
        &tried,
        says_tried()
            .replace(&two, &format!("{two}{others}"))
            .as_bytes(),
    );

    // While capture is paused no session is captured.
    write(&format!("{register}/state/paused"), b"");
    let ran = fixture.run(&["repair"]);
    assert_eq!(
        (ran.status, says(&ran, "events")),
        (0, "put back 1 event: 0 settled, 1 waits, 0 failed again")
    );
    assert_eq!(fixture.queued(), [name(1), name(2)]);
    let now = says_tried();
    assert!(
        !now.contains(&name(1)) && now.contains(&count(2, 2)),
        "{now}"
    );

    // A file of a newer version is not written over.
    let newer = br#"{"decided":[],"events":{},"t":"tried","v":3}"#;
    write(&tried, newer);
    fs::rename(format!("{register}/events/{}", name(1)), &aside).unwrap();
    let ran = fixture.run(&["repair"]);
    assert!(says(&ran, "events").contains("1 waits"), "{}", ran.out);
    assert_eq!(fs::read(&tried).unwrap(), newer);
}

// REQ-INST-006, REQ-CAPTURE-008: a repair that is stopped anywhere loses no event. The next one or the next drain has it.
#[test]
fn no_event_is_lost_when_a_repair_ends_anywhere() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    fixture.stop(1, &session, &fixture.of_agent("p/s.jsonl"));
    fixture.stop(2, &session, &fixture.of_agent("p/s.jsonl"));
    set_aside(&fixture);
    fixture.place("p/s.jsonl", CLAUDE);
    let start = fixture.dir.at("start");
    copy(&fixture.register(), &start);
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let ran = run_on(&["repair"], &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.out);
    let (calls, changes) = (machine.calls, std::mem::take(&mut machine.changes));
    drop(machine);
    let refs = fixture.refs();
    for at in changes.into_iter().chain([calls]) {
        for fault in [Fault::Fails, Fault::EndsAfter] {
            copy(&start, &fixture.register());
            let mut machine = Disturbed::new(&fixture.code);
            machine.drains = true;
            machine.fault = Some((at, fault));
            run_on(&["repair"], &mut machine);
            drop(machine);
            let ran = fixture.run(&["repair"]);
            assert_eq!(ran.status, 0, "{at} {fault:?}: {}", ran.out);
            fixture.drain_with(&mut Disturbed::new(&fixture.code));
            let sessions = |refs: &str| {
                let lines = refs.lines().filter(|line| line.contains("/sessions/"));
                lines.map(str::to_string).collect::<Vec<_>>()
            };
            assert_eq!(sessions(&fixture.refs()), sessions(&refs), "{at} {fault:?}");
            assert!(fixture.queued().is_empty(), "{at} {fault:?}");
            assert!(fixture.names("events/failed").is_empty(), "{at} {fault:?}");
        }
    }
}

// REQ-INST-006: what keeps the events from being tried is said, and they wait. An event that cannot be moved stays.
#[test]
fn events_that_cannot_be_tried_wait_and_the_reason_is_named() {
    let fixture = Fixture::with_store("sha1");
    fixture.stop(1, &claude("gone"), &fixture.of_agent("p/gone"));
    set_aside(&fixture);

    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    machine.keeps = Some("events/failed/");
    let ran = run_on(&["repair"], &mut machine);
    drop(machine);
    assert_eq!((ran.status, says(&ran, "events")), (2, "none had failed"));
    let what = "the events that failed cannot be tried again: ";
    assert!(remains(&ran)[0].starts_with(what), "{}", ran.out);
    assert_eq!(fixture.names("events/failed"), [name(1)]);

    let setting = "register.maxTranscriptBytes";
    git(&fixture.code, &["config", setting, "much"]);
    let ran = fixture.run(&["repair"]);
    let line = "put back 1 event: 0 settled, 1 waits, 0 failed again";
    assert_eq!((ran.status, says(&ran, "events")), (2, line));
    let [remains] = remains(&ran)[..] else {
        panic!("{}", ran.out)
    };
    assert!(
        remains.starts_with(&format!("{what}{setting}")),
        "{remains}"
    );
    assert!(!remains.contains("much"), "{remains}");
    let advice = "to see where it is set, and correct it there; then run this again";
    assert!(remains.ends_with(advice), "{remains}");
    git(&fixture.code, &["config", "--unset", setting]);
    fixture.drain_with(&mut Disturbed::new(&fixture.code));
    assert!(fixture.logged().last().unwrap().contains("tries=1"));
}

/// Puts what is in the queue into `events/failed`, as if it had been set aside.
fn move_aside(fixture: &Fixture, number: u64) {
    let events = format!("{}/events", fixture.register());
    fs::create_dir_all(format!("{events}/failed")).unwrap();
    let name = name(number);
    fs::rename(
        format!("{events}/{name}"),
        format!("{events}/failed/{name}"),
    )
    .unwrap();
}

// REQ-INST-006, REQ-CAPTURE-008, ARCHITECTURE section 5.1: nothing can be added to a ledger of a newer format, so no event is
// tried, none failed again, and the person learns why.
#[test]
fn a_ledger_of_a_newer_format_lets_the_events_wait() {
    let fixture = Fixture::with_store("sha1");
    fixture.stop(1, &claude("gone"), &fixture.of_agent("p/gone"));
    move_aside(&fixture, 1);
    let newer = plant::commit(
        &fixture.store(),
        &[file("format", "gitregister-ledger 2\n")],
    );
    plant::point(&fixture.store(), LEDGER_REF, newer.as_str());
    let refs = fixture.refs();
    let ran = fixture.run(&["repair"]);
    let line = "put back 1 event: 0 settled, 1 waits, 0 failed again";
    assert_eq!((ran.status, says(&ran, "events")), (2, line), "{}", ran.out);
    let what = "the events that failed cannot be tried again: a newer gitregister wrote the ledger, and this one cannot add to it. Update gitregister; then run this again";
    assert!(remains(&ran).contains(&what), "{}", ran.out);
    assert_eq!((fixture.queued(), fixture.refs()), (vec![name(1)], refs));
    assert_eq!(fixture.names("events/failed"), [""; 0]);
    let tried = fs::read_to_string(format!("{}/state/tried", fixture.register()));
    assert!(!tried.unwrap_or_default().contains(&name(1)));
}

// REQ-INST-006, REQ-NFR-007: the same when Git cannot say which format the ledger has.
#[test]
fn a_ledger_whose_format_is_not_known_lets_the_events_wait() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    fixture.drain();
    fixture.stop(2, &claude(CLAUDE_ID), &transcript);
    move_aside(&fixture, 2);
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    machine.refuses = Some(":format");
    let ran = run_on(&["repair"], &mut machine);
    drop(machine);
    let line = "put back 1 event: 0 settled, 1 waits, 0 failed again";
    assert_eq!((ran.status, says(&ran, "events")), (2, line), "{}", ran.out);
    let what = "the events that failed cannot be tried again: Git could not say which format the ledger has, so nothing was added to it; then run this again";
    assert!(remains(&ran).contains(&what), "{}", ran.out);
    assert_eq!(fixture.queued(), [name(2)]);
    fixture.drain();
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-INST-006, ARCHITECTURE section 5.1: a commit that waits for a transcript, or for the end of a rebase, did not fail. What
// is known of another commit that waits is kept.
#[test]
fn a_commit_that_waits_did_not_fail() {
    let fixture = Fixture::with_store("sha1");
    let time = |seconds| {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = (BEGIN + seconds) * 1_000_000_000;
        machine.drains = true;
        machine
    };
    let commit = fixture.commit(11, &["x"]);
    // What the session has said so far ends before its commit.
    let text = fixture.told(CODEX, &commit);
    let call = text.find("\"id\":\"exec-1\"").unwrap();
    let until = text[..call].rfind('\n').unwrap() + 1;
    let transcript = fixture.place("c/s.jsonl", &text[..until]);
    let session = codex(CODEX_ID);
    let started = spoke(
        &fixture.code,
        BEGIN + 8,
        Phase::Start,
        &session,
        &transcript,
    );
    fixture.queue(1, started);
    fixture.queue_commit(2, 11, &commit);
    fixture.queue_commit(3, 11, &commit);
    fixture.drain_with(&mut time(20));
    assert_eq!(fixture.queued(), [name(2), name(3)]);

    move_aside(&fixture, 2);
    let ran = run_on(&["repair"], &mut time(21));
    let waits = "put back 1 event: 0 settled, 1 waits, 0 failed again";
    assert_eq!(
        (ran.status, says(&ran, "events")),
        (0, waits),
        "{}",
        ran.out
    );
    assert_eq!(remains(&ran), [""; 0]);
    assert_eq!(fixture.queued(), [name(2), name(3)]);
    let tried = fs::read_to_string(format!("{}/state/tried", fixture.register())).unwrap();
    let decided = format!("\"decided\":[\"{}\",\"{}\"]", name(2), name(3));
    assert!(tried.contains(&decided), "{tried}");

    // In the middle of a rebase nothing is decided.
    let rebase = format!("{}/.git/rebase-merge", fixture.code);
    fs::create_dir(&rebase).unwrap();
    move_aside(&fixture, 2);
    let ran = run_on(&["repair"], &mut time(22));
    assert_eq!(
        (ran.status, says(&ran, "events")),
        (0, waits),
        "{}",
        ran.out
    );
    fs::remove_dir(&rebase).unwrap();

    // With the rest of the transcript it is settled.
    fixture.place("c/s.jsonl", &text);
    let stopped = spoke(
        &fixture.code,
        BEGIN + 30,
        Phase::Stop,
        &session,
        &transcript,
    );
    fixture.queue(4, stopped);
    move_aside(&fixture, 2);
    let ran = run_on(&["repair"], &mut time(31));
    let settled = "put back 1 event: 1 settled, 0 wait, 0 failed again";
    assert_eq!((ran.status, says(&ran, "events")), (0, settled));
    assert_eq!(fixture.links(&commit).len(), 1);
}

// REQ-INST-006, DECISIONS D41, D85, D94: what drains leave in `state/drains` where there are no locks goes by age, as a drain would
// remove it, and else on the word of a person. A repair beside an active drain now waits, then gives way, as for a busy lock.
#[test]
fn the_notes_of_drains_go_when_nothing_is_running() {
    let fixture = Fixture::with_store("sha1");
    let directory = format!("{}/state/drains", fixture.register());
    let now = 1_800_000_000;
    let leave = |name: &str, age: u64| {
        write(&format!("{directory}/{name}"), b"");
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(now - age);
        let mut file = fs::File::options();
        let file = file.write(true).open(format!("{directory}/{name}"));
        file.unwrap().set_modified(time).unwrap();
    };
    // As a drain names its file. The time of the file is another one, as after a copy of the repository.
    let of_a_drain = |age: u64| format!("{:020}-{:016x}", (now - age) * 1_000_000_000, age);
    let run = |arguments: &[&str]| {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = now * 1_000_000_000;
        machine.without_locks = true;
        let ran = run_on(arguments, &mut machine);
        if ran.status == 2 && ran.err.contains("another gitregister command") {
            assert_eq!(machine.pauses, 200);
        }
        ran
    };
    // An empty directory says nothing.
    fs::create_dir_all(&directory).unwrap();
    assert_eq!(run(&["repair"]).out, NOTHING);

    leave(&of_a_drain(300), 2);
    let busy = |ran: Ran| {
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(
            ran.err.contains("another gitregister command is running")
                && ran.err.contains("repair --nothing-running"),
            "{}",
            ran.err
        );
    };
    busy(run(&["repair"]));
    // `status` means the same drains.
    let running = |machine: Ran| {
        let drain = machine.json().get("drain").cloned().unwrap();
        drain.get("runningSeconds").and_then(Json::as_u64)
    };
    assert_eq!(running(run(&["status", "--json"])), Some(300));
    let oldest = of_a_drain(3_540);
    leave(&oldest, 7_000);
    leave("of nobody", 0);
    // A directory announces an active drain too, even with an unrecognised name.
    let dir = format!("{directory}/directory");
    fs::create_dir(&dir).unwrap();
    fs::File::open(&dir)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(now - 60))
        .unwrap();
    let before = fixture.everything();
    busy(run(&["repair"]));
    assert!(fixture.everything() == before);
    // The old announcements were taken while repair first announced itself.
    leave(&of_a_drain(3_601), 0);
    leave("of somebody", 3_601);
    busy(run(&["repair"]));
    assert!(fixture.everything() == before);
    assert!(fs::exists(&dir).unwrap());

    // One that cannot be removed is named, and the others go.
    let mut machine = Disturbed::new(&fixture.code);
    machine.now = now * 1_000_000_000;
    machine.keeps = Some(oldest.clone().leak());
    let ran = run_on(&["repair", "--nothing-running"], &mut machine);
    drop(machine);
    assert_eq!(
        (ran.status, says(&ran, "leftovers")),
        (2, "removed 3 notes of drains")
    );
    let [remains] = remains(&ran)[..] else {
        panic!("{}", ran.out)
    };
    let what = format!(
        "{:?} could not be removed: ",
        format!("{directory}/{oldest}")
    );
    assert!(remains.starts_with(&what), "{remains}");

    // With locks too.
    let ran = fixture.run(&["repair", "--nothing-running"]);
    assert_eq!(
        (ran.status, says(&ran, "leftovers")),
        (0, "removed 1 note of a drain")
    );
    assert!(fixture.names("state/drains").is_empty());
    assert_eq!(run(&["repair", "--nothing-running"]).out, NOTHING);
}

// REQ-PRIV-004, REQ-INST-006: a register that is paused is in good order, and stays paused.
#[test]
fn a_pause_is_no_failure() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    assert_eq!(planted.verify().status, 0);
    assert_eq!(fixture.run(&["repair"]).status, 0);
    fixture.wait_for_lock();
    let healthy = fixture.run(&["doctor"]);
    for arguments in [&["pause"][..], &["private", session(1).as_str()]] {
        assert_eq!(fixture.run(arguments).status, 0, "{arguments:?}");
    }
    let state = everything(&format!("{}/state", fixture.register()));
    fixture.wait_for_lock();
    let paused = fixture.run(&["doctor"]);
    assert!(
        (paused.status, &paused.out) == (healthy.status, &healthy.out),
        "before: {}\n{}\nafter: {}\n{}",
        healthy.status,
        healthy.out,
        paused.status,
        paused.out
    );
    let ran = fixture.run(&["repair"]);
    assert_eq!((ran.status, ran.out.as_str()), (0, NOTHING));
    assert_eq!(fixture.run(&["verify"]).status, 0);
    assert!(everything(&format!("{}/state", fixture.register())) == state);
}

/// How a file of a single object is damaged. The first four are no object any more: Git finds nothing in them.
const NO_OBJECT: [Harm; 4] = [Harm::Empty, Harm::Other, Harm::Start, Harm::Zeros];
/// Git takes these for the object until it reads them to their end.
const CUT: [Harm; 2] = [Harm::End, Harm::Half];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Harm {
    Empty,
    Other,
    /// The first 8 bytes alone.
    Start,
    /// Zeros from the 12th byte on.
    Zeros,
    /// Without the last 4 bytes.
    End,
    Half,
}

/// What a file has in it when it is damaged in this way.
fn harmed(whole: &[u8], harm: Harm) -> Vec<u8> {
    let mut bytes = whole.to_vec();
    match harm {
        Harm::Empty => bytes.clear(),
        Harm::Other => bytes = b"no object at all".to_vec(),
        Harm::Start => bytes.truncate(8),
        Harm::Zeros => bytes.iter_mut().skip(12).for_each(|byte| *byte = 0),
        Harm::End => bytes.truncate(whole.len() - 4),
        Harm::Half => bytes.truncate(whole.len() / 2),
    }
    bytes
}

/// Damages the file of a single object, which is read-only, and gives what is in it now.
fn harm(path: &str, harm: Harm) -> Vec<u8> {
    let bytes = harmed(&fs::read(path).unwrap(), harm);
    put(path, &bytes);
    bytes
}

/// Puts a file in the place of the one of a single object, if one is there.
fn put(path: &str, bytes: &[u8]) {
    let _ = fs::remove_file(path);
    write(path, bytes);
}

/// What `zlib` makes of a text that it does not make smaller.
fn stored(text: &[u8]) -> Vec<u8> {
    let length = u16::try_from(text.len()).unwrap();
    let (mut low, mut high) = (1u32, 0u32);
    for byte in text {
        low = (low + u32::from(*byte)) % 65_521;
        high = (high + low) % 65_521;
    }
    let mut bytes = vec![0x78, 0x01, 0x01];
    bytes.extend(length.to_le_bytes());
    bytes.extend((!length).to_le_bytes());
    bytes.extend(text);
    bytes.extend((high << 16 | low).to_be_bytes());
    bytes
}

/// Numbers that look random and are the same each time.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from((self.0 >> 16) % u64::try_from(bound).unwrap()).unwrap()
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len())]
    }
}

/// Where the second copy of each object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Second {
    Pack,
    PackWithoutIndex,
    /// In a pack with a file that keeps it.
    Kept,
}

const SECOND: [Second; 3] = [Second::Pack, Second::PackWithoutIndex, Second::Kept];

/// A store in which each object that a ref needs is there twice: as a single one and in one pack.
struct Twice {
    planted: Planted,
    /// The path of the pack without its ending.
    pack: String,
    /// The objects, each with the place in the pack at which it begins.
    objects: Vec<(String, usize)>,
}

impl Twice {
    fn new(planted: Planted, second: Second) -> Twice {
        let store = &planted.store;
        git(store, &["repack", "-a", "-d", "-q"]);
        let entries = fs::read_dir(format!("{store}/objects/pack")).unwrap();
        let mut paths = entries.map(|entry| entry.unwrap().path());
        let pack = paths.find(|path| path.extension().unwrap() == "pack");
        let pack = pack.unwrap().with_extension("");
        let pack = pack.to_str().unwrap().to_string();
        let listed = git(store, &["verify-pack", "-v", &format!("{pack}.idx")]);
        let objects = listed.lines().filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            let is_object = ["blob", "tree", "commit"].contains(words.get(1)?);
            is_object.then(|| (words[0].to_string(), words[4].parse().unwrap()))
        });
        let objects = objects.collect();
        let ends: Vec<&str> = [".pack", ".idx", ".rev"]
            .into_iter()
            .filter(|end| fs::exists(format!("{pack}{end}")).unwrap())
            .collect();
        for end in &ends {
            fs::rename(format!("{pack}{end}"), planted.fixture.dir.at(end)).unwrap();
        }
        let bytes = fs::read(planted.fixture.dir.at(".pack")).unwrap();
        git_with(store, &["unpack-objects", "-q"], &bytes);
        for end in &ends {
            if second != Second::PackWithoutIndex || *end == ".pack" {
                fs::rename(planted.fixture.dir.at(end), format!("{pack}{end}")).unwrap();
            }
        }
        if second == Second::Kept {
            write(&format!("{pack}.keep"), b"");
        }
        Twice {
            planted,
            pack,
            objects,
        }
    }

    fn single(&self, object: usize) -> String {
        file_of(&self.planted.store, &self.objects[object].0)
    }

    /// Damages the copy in the pack.
    fn harm_in_pack(&self, object: usize) {
        let path = format!("{}.pack", self.pack);
        let mut bytes = fs::read(&path).unwrap();
        let at = self.objects[object].1 + 5;
        bytes[at..at + 4].iter_mut().for_each(|byte| *byte ^= 0xff);
        put(&path, &bytes);
    }

    /// Whether a copy of the object is whole, among the single ones or in a pack.
    fn has_whole(&self, object: usize) -> bool {
        let id = &self.objects[object].0;
        let format = match id.len() {
            40 => "sha1",
            _ => "sha256",
        };
        let other = self.planted.fixture.dir.at("alone.git");
        let from = format!("{}/objects", self.planted.store);
        [&id[..2], "pack"].into_iter().any(|part| {
            let _ = fs::remove_dir_all(&other);
            let init = [
                "init",
                "-q",
                "--bare",
                &format!("--object-format={format}"),
                &other,
            ];
            git(&self.planted.store, &init);
            let part_of = format!("{from}/{part}");
            if fs::exists(&part_of).unwrap() {
                copy(&part_of, &format!("{other}/objects/{part}"));
            }
            let pack = self.pack.rsplit_once('/').unwrap().1;
            let pack = format!("{other}/objects/pack/{pack}");
            let has = |end: &str| fs::exists(format!("{pack}{end}")).unwrap();
            if has(".pack") && !has(".idx") {
                git(&other, &["index-pack", &format!("{pack}.pack")]);
            }
            let mut read = std::process::Command::new("git");
            read.args([&format!("--git-dir={other}"), "cat-file", "-t", id]);
            read.env_remove("GIT_DIR").envs([crate::support::ceiling()]);
            let kind = read.output().unwrap();
            let kind = String::from_utf8(kind.stdout).unwrap();
            let mut read = std::process::Command::new("git");
            read.args([&format!("--git-dir={other}"), "cat-file", kind.trim(), id]);
            read.env_remove("GIT_DIR").envs([crate::support::ceiling()]);
            !kind.is_empty() && read.output().unwrap().status.success()
        })
    }
}

/// The file that a single object has.
fn file_of(store: &str, id: &str) -> String {
    format!("{store}/objects/{}/{}", &id[..2], &id[2..])
}

/// Every object that a ref needs.
fn needed(store: &str) -> Vec<String> {
    let args = ["rev-list", "--objects", "--no-object-names", "--all"];
    git(store, &args).lines().map(str::to_string).collect()
}

/// Runs a command with this Git. Gives what it said and the commands of Git.
fn with_git(
    planted: &Planted,
    program: &std::path::Path,
    arguments: &[&str],
) -> (Ran, Vec<String>) {
    let mut machine = Disturbed::on(Counted::new(&planted.fixture, program).host());
    let ran = run_on(arguments, &mut machine);
    let commands = std::mem::take(&mut machine.git);
    (ran, commands)
}

/// One repair with this Git puts everything in order, and `verify` finds nothing.
#[track_caller]
fn is_whole_after_one(planted: &Planted, program: &std::path::Path, what: &str) -> Ran {
    let ran = with_git(planted, program, &["repair"]).0;
    let program = program.display();
    assert_eq!(ran.status, 0, "{what}, {program}: {}", ran.out);
    assert!(remains(&ran).is_empty(), "{what}: {}", ran.out);
    let checked = planted.verify();
    assert_eq!(checked.status, 0, "{what}, {program}: {}", checked.out);
    ran
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 7: what is damaged once and whole once is whole after one repair. With more
// damages at once, also some that leave nothing whole, no object that a ref needs loses its last whole copy.
// model: Store.OneRepairIsEnough, Store.WhatIsNeededIsNeverDeleted
#[test]
fn what_has_one_whole_copy_is_whole_after_one_repair() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let ways = [NO_OBJECT.as_slice(), &CUT].concat();
    for (at, program) in gits().iter().enumerate() {
        for second in SECOND {
            let format = ["sha1", "sha256"][(at + second as usize) % 2];
            let twice = Twice::new(Planted::new(format), second);
            let register = twice.planted.fixture.register();
            let start = twice.planted.fixture.dir.at("start");
            copy(&register, &start);
            // One damage, twice in each kind of copy.
            for number in 0..4 {
                copy(&start, &register);
                let object = rng.below(twice.objects.len());
                let what = if number % 2 == 0 || second == Second::PackWithoutIndex {
                    let way = rng.pick(&ways);
                    harm(&twice.single(object), way);
                    format!("{second:?}, object {object}, {way:?}")
                } else {
                    twice.harm_in_pack(object);
                    format!("{second:?}, object {object}, in the pack")
                };
                is_whole_after_one(&twice.planted, program, &what);
            }
            // Up to five, and one object in three has no whole copy then.
            for _ in 0..2 {
                copy(&start, &register);
                let mut what = format!("{second:?}");
                for _ in 0..=rng.below(5) {
                    let object = rng.below(twice.objects.len());
                    let kind = rng.below(6);
                    if kind < 4 {
                        let way = rng.pick(&ways);
                        harm(&twice.single(object), way);
                        what.push_str(&format!("; {object} {way:?}"));
                    }
                    if kind > 2 && second != Second::PackWithoutIndex {
                        twice.harm_in_pack(object);
                        what.push_str(&format!("; {object} in the pack"));
                    }
                }
                let whole: Vec<bool> = (0..twice.objects.len())
                    .map(|object| twice.has_whole(object))
                    .collect();
                let (ran, _) = with_git(&twice.planted, program, &["repair"]);
                for (object, was_whole) in whole.iter().enumerate() {
                    let is_there = !was_whole || twice.has_whole(object);
                    assert!(is_there, "{what}: object {object} is gone: {}", ran.out);
                }
                let is_whole = whole.iter().all(|whole| *whole);
                assert_eq!(ran.status == 0, is_whole, "{what}: {}", ran.out);
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 points 7 and 8: there is no whole copy of an object that a ref needs. What is left of
// it stays as it is and is named, and no ref is given up for it. A file with nothing in it is nothing that is left.
// model: Store.TheLastTraceStays
#[test]
fn what_is_left_of_a_needed_object_stays() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for (at, program) in gits().iter().enumerate() {
        let format = ["sha1", "sha256"][at % 2];
        let twice = Twice::new(Planted::new(format), Second::Pack);
        let register = twice.planted.fixture.register();
        let start = twice.planted.fixture.dir.at("start");
        copy(&register, &start);
        for (number, way) in [NO_OBJECT.as_slice(), &CUT]
            .concat()
            .into_iter()
            .enumerate()
        {
            copy(&start, &register);
            let object = rng.below(twice.objects.len());
            if number % 2 == 0 {
                twice.harm_in_pack(object);
            } else {
                for end in ["pack", "idx", "rev"] {
                    let _ = fs::remove_file(format!("{}.{end}", twice.pack));
                }
            }
            let path = twice.single(object);
            let bytes = harm(&path, way);
            let what = format!("object {object}, {way:?}, {number}");
            for _ in 0..2 {
                let (ran, _) = with_git(&twice.planted, program, &["repair"]);
                assert_eq!(ran.status, 2, "{what}: {}", ran.out);
                if way == Harm::Empty {
                    assert!(!fs::exists(&path).unwrap(), "{what}: {}", ran.out);
                    continue;
                }
                assert_eq!(fs::read(&path).unwrap(), bytes, "{what}: {}", ran.out);
                let named = remains(&ran).join("\n");
                let is_named = named.contains(&format!("move {path:?} out of the store"));
                assert!(is_named, "{what}: {}", ran.out);
                for word in ["update-ref", "import", "copy of the register"] {
                    assert!(!named.contains(word), "{what}: {}", ran.out);
                }
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 7: no Git writes a blob or a tree again whose name a file has, whatever is in it.
// So such a file goes before the repair writes.
// model: Store.RefsNameWhatIsThere
#[test]
fn an_empty_file_is_gone_before_repair_writes() {
    for program in gits() {
        let mut planted = Planted::new("sha1");
        let before: BTreeSet<String> = needed(&planted.store).into_iter().collect();
        let old = planted.head.as_str().to_string();
        let half = half_done(&mut planted, 1);
        let now: BTreeSet<String> = needed(&planted.store).into_iter().collect();
        let register = planted.fixture.register();
        let start = planted.fixture.dir.at("start");
        copy(&register, &start);
        // The entry, and the trees above it.
        let written: Vec<&String> = before.difference(&now).filter(|id| **id != old).collect();
        assert!(written.len() > 2);
        for id in written {
            for way in [Harm::Empty, Harm::Other] {
                copy(&start, &register);
                let path = file_of(&planted.store, id);
                harm(&path, way);
                let ran = is_whole_after_one(&planted, &program, &format!("{id} {way:?}"));
                let done = "completed 1 capture, which had no entry in the ledger";
                assert_eq!(says(&ran, "captures"), done);
                let removed = says(&ran, "leftovers");
                assert_eq!(
                    removed,
                    if way == Harm::Empty {
                        "removed 1 unfinished file"
                    } else {
                        "removed 1 damaged file"
                    },
                    "{}",
                    ran.out
                );
                assert!(ledger_paths(&planted.store).contains(&half.path().to_string()));
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 7: beside a file that is no object the newer Git does not pack.
// model: Store.OneRepairIsEnough
#[test]
fn a_file_that_is_no_object_goes_before_the_gc() {
    for program in gits() {
        for way in NO_OBJECT {
            for is_needed in [true, false] {
                let planted = Planted::new("sha1");
                let copy = single_transcript(&planted);
                let whole = fs::read(&copy).unwrap();
                git(&planted.store, &["repack", "-a", "-d", "-q"]);
                let path = match is_needed {
                    true => copy,
                    false => file_of(&planted.store, &"12".repeat(20)),
                };
                put(&path, &harmed(&whole, way));
                let what = format!("{way:?}, needed: {is_needed}");
                let ran = is_whole_after_one(&planted, &program, &what);
                let removed = says(&ran, "leftovers");
                assert_eq!(
                    removed,
                    if way == Harm::Empty {
                        "removed 1 unfinished file"
                    } else {
                        "removed 1 damaged file"
                    },
                    "{what}: {}",
                    ran.out
                );
                assert!(!fs::exists(&path).unwrap(), "{what}");
            }
        }
    }
}

// REQ-INST-006, DECISIONS D96 point 7: Git stops at a file whose first bytes name no kind of object. That is no proof of
// anything, so the file stays, and is named. The names after it are asked all the same.
#[test]
fn a_file_at_which_git_stops_stays_and_is_named() {
    for program in gits() {
        for is_needed in [true, false] {
            let planted = Planted::new("sha1");
            let copy = single_transcript(&planted);
            git(&planted.store, &["repack", "-a", "-d", "-q"]);
            let path = match is_needed {
                true => copy,
                false => file_of(&planted.store, &"12".repeat(20)),
            };
            let bytes = stored(b"blnb 5\0hello");
            put(&path, &bytes);
            // One before it and one after it in the order of the names.
            let others = ["00", "ff"].map(|two| file_of(&planted.store, &two.repeat(20)));
            others.iter().for_each(|other| put(other, b"garbage"));
            for turn in 0..2 {
                let (ran, _) = with_git(&planted, &program, &["repair"]);
                if is_needed && !fs::exists(&path).unwrap() {
                    // The older Git reads the pack first and never the file, and takes away what a pack has.
                    assert_ne!(program, gits()[0]);
                    assert_eq!((ran.status, remains(&ran).len()), (0, 0), "{}", ran.out);
                    assert_eq!(planted.verify().status, 0);
                    write(&path, &bytes);
                    break;
                }
                assert_eq!(ran.status, 2, "{}", ran.out);
                let done = ["removed 2 damaged files", "none to remove"][turn];
                assert_eq!(says(&ran, "leftovers"), done, "{}", ran.out);
                let named = remains(&ran).join("\n");
                assert!(named.contains(&format!("{path:?}")), "{}", ran.out);
                assert!(!named.contains("update-ref"), "{}", ran.out);
                assert_eq!(fs::read(&path).unwrap(), bytes);
                assert!(!others.iter().any(|other| fs::exists(other).unwrap()));
            }
            fs::rename(&path, planted.fixture.dir.at("out of the store")).unwrap();
            is_whole_after_one(&planted, &program, "without the file");
        }
    }
}

// REQ-INST-006, DECISIONS D96 point 7: the audit's case. The newer Git reads the single copy first, which was cut, and a pack
// has the object whole.
// model: Store.RepairSaysInOrderOnlyWhenItIs
#[test]
fn a_cut_copy_is_put_right_by_one_repair() {
    let name = session_ref(session(1).id().as_str()).unwrap();
    for program in gits() {
        for way in CUT {
            for file in ["/manifest", "format", "ledger"] {
                let mut planted = Planted::new("sha1");
                let half = half_done(&mut planted, 1);
                let of = match file {
                    "ledger" => format!("{LEDGER_REF}:format"),
                    file => {
                        let inside = ["ls-tree", "-r", "--name-only", &name];
                        let inside = git(&planted.store, &inside);
                        let path = inside.lines().find(|path| path.ends_with(file));
                        format!("{name}:{}", path.unwrap())
                    }
                };
                let id = git(&planted.store, &["rev-parse", &of]);
                let path = file_of(&planted.store, id.trim_end());
                let whole = fs::read(&path).unwrap();
                git(&planted.store, &["repack", "-a", "-d", "-q"]);
                put(&path, &harmed(&whole, way));
                let ran = is_whole_after_one(&planted, &program, &format!("{file} {way:?}"));
                assert_eq!(
                    says(&ran, "captures"),
                    "completed 1 capture, which had no entry in the ledger"
                );
                assert_eq!(says(&ran, "sessions"), "all valid");
                assert!(ledger_paths(&planted.store).contains(&half.path().to_string()));
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 5: the copies in the pack are damaged and the single ones are whole. What goes
// by the names in a pack takes the whole ones away.
// model: Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_damaged_pack_beside_whole_copies_loses_nothing() {
    for program in gits() {
        let twice = Twice::new(Planted::new("sha1"), Second::Pack);
        for object in 0..twice.objects.len() {
            twice.harm_in_pack(object);
        }
        // Something for the question to find, beside which the packs are asked.
        put(&file_of(&twice.planted.store, &"12".repeat(20)), b"");
        is_whole_after_one(&twice.planted, &program, "every object");
        assert_eq!(needed(&twice.planted.store).len(), twice.objects.len());
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 9: Git leaves out by name what a kept pack has, unless it is told to read it.
// Where the copy there is the damaged one, the whole one would go.
// model: Store.RefsNameWhatIsThere, Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_kept_pack_costs_no_whole_copy() {
    whole_after_a_drain(true);
    for program in gits() {
        let twice = Twice::new(Planted::new("sha1"), Second::Kept);
        for object in 0..twice.objects.len() {
            twice.harm_in_pack(object);
        }
        is_whole_after_one(&twice.planted, &program, "every object");
        assert!(fs::exists(format!("{}.keep", twice.pack)).unwrap());
        repairs(&twice.planted.fixture, &["repair"]);
    }
}

// REQ-STORE-007, DECISIONS D96 point 9: the same word is given to the `gc` of a drain.
#[test]
fn the_gc_of_a_drain_reads_what_a_kept_pack_has_too() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    crate::drain::due::due(&mut machine);
    fixture.drain_with(&mut machine);
    let packs = machine
        .git
        .iter()
        .filter(|command| command.contains(" gc "));
    let packs: Vec<&String> = packs.collect();
    let [pack] = packs[..] else {
        panic!("{:?}", machine.git)
    };
    assert!(pack.contains("-c repack.packKeptObjects=true"), "{pack}");
}

// REQ-INST-006, REQ-STORE-007: a ref names nothing. Every object that is there is there afterwards, and also what Git cannot
// be asked about any more stays.
// model: Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_ref_that_leads_nowhere_costs_nothing() {
    let nothing = "2".repeat(40);
    let one = session_ref(session(1).id().as_str()).unwrap();
    for program in gits() {
        for name in ["refs/heads/mine", "HEAD", LEDGER_REF, &one] {
            for content in [&nothing[..], "garbage"] {
                if (name, content) == ("HEAD", "garbage") {
                    // To Git that is no repository.
                    continue;
                }
                let planted = Planted::new("sha1");
                let objects = left(&planted.fixture).2;
                let odd = file_of(&planted.store, &"12".repeat(20));
                put(&odd, b"garbage");
                let file = format!("{}/{name}", planted.store);
                write(&file, format!("{content}\n").as_bytes());
                let (ran, commands) = with_git(&planted, &program, &["repair"]);
                assert_eq!(ran.status, 2, "{name}: {}", ran.out);
                // Nobody can tell that nothing needs it.
                assert!(ran.out.contains(&format!("{odd:?}")), "{name}: {}", ran.out);
                assert_eq!(fs::read(&odd).unwrap(), b"garbage", "{name}");
                // Git would stop, whoever made the ref.
                let packs = commands.iter().any(|command| command.contains(" gc "));
                assert!(!packs, "{name}, {content}: {commands:?}");
                fs::remove_file(&odd).unwrap();
                fs::remove_file(&file).unwrap();
                write(
                    &format!("{}/HEAD", planted.store),
                    b"ref: refs/heads/none\n",
                );
                let now = left(&planted.fixture).2;
                assert!(objects.iter().all(|object| now.contains(object)), "{name}");
            }
        }
    }
}

// REQ-INST-006, DECISIONS D96 point 7: a `git gc` that stops at an object leaves a pack that is not finished, each time a new one.
// model: Store.RepairLeavesNothingUnfinished
#[test]
fn a_gc_that_failed_leaves_no_unfinished_pack() {
    for program in gits() {
        for way in CUT {
            let planted = Planted::new("sha1");
            harm(&single_transcript(&planted), way);
            for _ in 0..3 {
                let (ran, commands) = with_git(&planted, &program, &["repair"]);
                assert_eq!(ran.status, 2, "{way:?}: {}", ran.out);
                let packs = commands.iter().filter(|command| command.contains(" gc "));
                assert_eq!(packs.count(), 1, "{way:?}: {}", ran.out);
                assert_eq!(says(&ran, "leftovers"), "none to remove");
                let left = fs::read_dir(format!("{}/objects/pack", planted.store)).unwrap();
                let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
                assert!(left.is_empty(), "{way:?}: {left:?}");
            }
        }
    }
}

// REQ-INST-006, DECISIONS D96 point 8: with the damaged file in its place an import writes nothing. So the file is what a person
// is told to move, and only then the ref to delete and the file to import. Followed word by word, everything is in order.
#[test]
fn repair_names_the_damaged_file_and_not_the_ref() {
    let name = session_ref(session(1).id().as_str()).unwrap();
    for program in gits() {
        for way in [Harm::Other, Harm::Zeros, Harm::End, Harm::Half] {
            for file in ["/manifest", "/transcript"] {
                let planted = Planted::new("sha1");
                let inside = git(&planted.store, &["ls-tree", "-r", &name]);
                let line = inside.lines().find(|line| line.ends_with(file));
                let id = line.unwrap().split_whitespace().nth(2).unwrap();
                harm(&file_of(&planted.store, id), way);
                let what = format!("{file} {way:?}");

                let (ran, _) = with_git(&planted, &program, &["repair"]);
                assert_eq!(ran.status, 2, "{what}: {}", ran.out);
                for word in ["update-ref", "import", "git fsck"] {
                    assert!(!ran.out.contains(word), "{what}: {}", ran.out);
                }
                let json = with_git(&planted, &program, &["repair", "--json"]).0;
                assert!(!json.out.contains("update-ref"), "{what}: {}", json.out);
                // The one path that is to be moved.
                let named = remains(&ran).join("\n");
                let moved: Vec<&str> = named
                    .split("move \"")
                    .skip(1)
                    .map(|rest| rest.split_once("\" out of the store").unwrap().0)
                    .collect();
                assert_eq!(moved, [file_of(&planted.store, id)], "{what}: {}", ran.out);
                fs::rename(moved[0], planted.fixture.dir.at("moved")).unwrap();

                let (ran, _) = with_git(&planted, &program, &["repair"]);
                assert_eq!(ran.status, 2, "{what}: {}", ran.out);
                // Both sessions have the same transcript.
                let count = if file == "/transcript" { 2 } else { 1 };
                assert_eq!(remains(&ran).len(), count, "{what}: {}", ran.out);
                for remains in remains(&ran) {
                    let command = for_import(remains);
                    assert!(in_a_shell(command), "{command}");
                }
                is_whole_after_one(&planted, &program, &what);
            }
        }
    }
}

// REQ-INST-006, DECISIONS D96 points 7 and 8: the file of a transcript is damaged, and so is the copy in the pack. A person who moved the
// file out of the store was promised to hear what is lost. The size of such a transcript is right, so a look at that finds nothing.
// Of a file whose object the pack has whole nobody says that it is lost.
#[test]
fn whoever_moved_the_damaged_file_out_hears_what_is_lost() {
    let names = [1, 2].map(|number| session_ref(session(number).id().as_str()).unwrap());
    for program in gits() {
        let twice = Twice::new(Planted::new("sha1"), Second::Pack);
        let planted = &twice.planted;
        let place = |path: &str| {
            let is_it = |id: &(String, usize)| path == file_of(&planted.store, &id.0);
            twice.objects.iter().position(is_it).unwrap()
        };
        let lost = single_transcript(planted);
        harm(&lost, Harm::End);
        twice.harm_in_pack(place(&lost));
        let whole_in_pack = single(planted, &format!("{LEDGER_REF}:format"));
        harm(&whole_in_pack, Harm::End);

        let (ran, _) = with_git(planted, &program, &["repair"]);
        let left = remains(&ran);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let packing = "not done, because Git stops at a damaged file";
        assert_eq!(says(&ran, "packing"), packing, "{}", ran.out);
        for word in ["whole copy", "update-ref", "import"] {
            assert!(!ran.out.contains(word), "{word}: {}", ran.out);
        }
        // Both have the same transcript.
        assert_eq!(says(&ran, "sessions"), "2 sessions not valid");
        for name in &names {
            let of = left.iter().find(|line| line.starts_with(name)).unwrap();
            assert!(of.contains("/transcript: "), "{of}");
            let first = "; see first what is said about the damaged file";
            assert!(of.ends_with(first), "{of}");
        }
        for path in [&lost, &whole_in_pack] {
            // The older Git reads the pack first, and never sees the second one.
            if path == &lost || program == gits()[0] {
                let file = format!("{path:?} is damaged and could not be put right");
                assert!(left.iter().any(|line| line.starts_with(&file)), "{left:?}");
            }
            fs::rename(path, planted.fixture.dir.at("moved")).unwrap();
        }

        for json in [false, true] {
            let arguments = &["repair", "--json"][..if json { 2 } else { 1 }];
            let (ran, _) = with_git(planted, &program, arguments);
            assert_eq!(ran.status, 2, "{}", ran.out);
            // An import would write nothing: Git takes the copy in the pack for the object.
            for word in ["update-ref", "import the file"] {
                assert!(!ran.out.contains(word), "{}", ran.out);
            }
            let why =
                "is damaged: Git finds 1 object in it that a ref of the store or its `HEAD` needs";
            assert!(ran.out.contains(why), "{}", ran.out);
            assert!(!ran.out.contains("damaged file"), "{}", ran.out);
        }
    }
}

// REQ-INST-006, DECISIONS D96 and D101: only the copy of a remote's ledger leads to nothing. It is named, and what is said of it helps.
// `verify` alone would find nothing.
#[test]
fn a_ref_of_a_remote_that_leads_nowhere_is_the_reason() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let name = "refs/register/remotes/origin/ledger";
        let nothing = "2".repeat(40);
        let file = format!("{}/{name}", planted.store);
        write(&file, format!("{nothing}\n").as_bytes());
        let (ran, _) = with_git(&planted, &program, &["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        assert_eq!(says(&ran, "sessions"), "all valid");
        let [reason] = remains(&ran)[..] else {
            panic!("{}", ran.out)
        };
        let start = format!(
            "{name} leads to an object that is missing or damaged, so no `git gc` gets through and no purge can end; if a pack or a file was moved out"
        );
        assert!(reason.starts_with(&start), "{reason}");
        let end = "; what it leads to goes then, also what cannot be read now; as long as the remote has it, the next command that needs it fetches it again";
        assert!(reason.ends_with(end), "{reason}");
        assert!(!ran.out.contains("does not remove it"), "{}", ran.out);
        assert_eq!(planted.verify().status, 0);

        let json = with_git(&planted, &program, &["repair", "--json"]).0;
        let steps = json.json();
        let steps = steps.get("steps").unwrap().as_array().unwrap();
        let left = steps
            .iter()
            .flat_map(|step| step.get("remaining").unwrap().as_array().unwrap())
            .collect::<Vec<_>>();
        let member = |name: &str| left[0].get(name).unwrap().as_str().unwrap().to_string();
        assert_eq!(left.len(), 1);
        assert_eq!(format!("{}; {}", member("what"), member("advice")), *reason);

        let command = command_for_ref(reason);
        assert!(command.ends_with(&format!(" -d '{name}' {nothing}")));
        assert!(in_a_shell(command));
        is_whole_after_one(&planted, &program, name);
    }
}

// REQ-INST-006: the ledger can be read only after the store was packed, so the files that are compared with it are looked at again
// then. What went at the first look is not forgotten.
#[test]
fn what_both_looks_removed_is_said() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let path = single(&planted, &format!("{LEDGER_REF}:format"));
        let whole = fs::read(&path).unwrap();
        git(&planted.store, &["repack", "-a", "-d", "-q"]);
        put(&path, &harmed(&whole, Harm::End));
        let fixture = Fixture::with_store("sha1");
        fixture.imported(EXAMPLE);
        let of_nobody = fs::read(fixture.state_file()).unwrap();
        let state = format!("{}/state/captured", planted.fixture.register());
        for (number, content) in [(3, b"garbage".to_vec()), (4, of_nobody)] {
            let path = format!("{state}/{}", session(number).id().as_str());
            write(&path, &content);
        }
        let ran = is_whole_after_one(&planted, &program, "the format");
        let rest = "; a command that needs such a file makes it again";
        // The older Git reads the pack first, and there is one look.
        let expected = match program == gits()[0] {
            true => format!("removed 1 file{rest}; then removed 1 file{rest}"),
            false => format!("removed 2 files{rest}"),
        };
        assert_eq!(says(&ran, "caches"), expected);
        assert_eq!(fs::read_dir(&state).unwrap().count(), 0);
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 7: when Git cannot be asked, nothing goes and nothing is written.
#[test]
fn without_an_answer_about_the_single_files_a_repair_ends() {
    for refused in ["Loose: git", "Packs: git"] {
        let mut planted = Planted::new("sha1");
        half_done(&mut planted, 1);
        put(&file_of(&planted.store, &"12".repeat(20)), b"garbage");
        let before = everything(&planted.fixture.register());
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.refuses = Some(refused);
        let ran = run_on(&["repair"], &mut machine);
        assert_eq!(ran.status, 2, "{}", ran.out);
        // The events come first, before the look that fails (ARCHITECTURE section 5.1, "The order of `repair`").
        assert_eq!(says(&ran, "events"), "none had failed");
        for step in ["captures", "caches", "sessions", "packing"] {
            assert!(says(&ran, step).starts_with("not looked at"), "{}", ran.out);
        }
        let [remains] = remains(&ran)[..] else {
            panic!("{}", ran.out)
        };
        assert!(remains.contains("run this again"), "{remains}");
        drop(machine);
        let mut now = everything(&planted.fixture.register());
        let mut before = before;
        for files in [&mut now, &mut before] {
            files.retain(|path, _| path.file_name().unwrap() != "lock");
        }
        assert!(now == before, "{refused}");
        // The lock is free again.
        planted.fixture.wait_for_lock();
    }
}

// REQ-INST-006: a file that this program may not open can be whole, and Git calls it missing all the same.
#[test]
fn a_file_that_cannot_be_opened_stays_and_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let planted = Planted::new("sha1");
    let path = file_of(&planted.store, &"12".repeat(20));
    put(&path, b"garbage");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o0)).unwrap();
    if fs::read(&path).is_ok() {
        return;
    }
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!(ran.status, 2, "{}", ran.out);
    let named = remains(&ran).join("\n");
    assert!(
        named.contains(&format!("{path:?} cannot be read")),
        "{}",
        ran.out
    );
    assert!(named.contains("check its permissions"), "{}", ran.out);
    assert!(fs::exists(&path).unwrap());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    planted.fixture.wait_for_lock();
    repairs(&planted.fixture, &["repair"]);
}

/// The same failure as in a_kept_pack_costs_no_whole_copy for the
/// detached drain. In the original --auto form, even a plain pack cost
/// the last copy. The damaged object is needed, and only whole loose.
pub(crate) fn whole_after_a_drain(kept: bool) {
    for program in gits() {
        let second = if kept { Second::Kept } else { Second::Pack };
        let twice = Twice::new(Planted::new("sha1"), second);
        let object = twice
            .objects
            .iter()
            .position(|(id, _)| id == twice.planted.head.as_str())
            .unwrap();
        twice.harm_in_pack(object);
        let fixture = &twice.planted.fixture;
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        let mut machine = Disturbed::on(Counted::new(fixture, &program).host());
        crate::drain::due::due(&mut machine);
        fixture.drain_with(&mut machine);
        assert!(
            machine
                .git
                .iter()
                .any(|cmd| cmd.contains(" gc ") && !cmd.contains("--auto")),
            "{:?}",
            machine.git
        );
        assert!(twice.has_whole(object), "{program:?}, kept {kept}");
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
        assert_eq!(twice.planted.verify().status, 0);
    }
}

// REQ-STORE-007. D90, D94. A failed index-pack is not proof of damage.
// model: Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_pack_that_a_ref_needs_stays() {
    let planted = Planted::new("sha1");
    let pack = lose_index(&planted);
    let old = fs::read(&pack).unwrap();
    let command = ["repair", "--nothing-running"];
    let mut machine = Disturbed::new(&planted.fixture.code);
    machine.without_locks = true;
    machine.answers = Some((
        "index-pack",
        register_host::Output {
            status: 128,
            stdout: vec![],
            stderr: b"fatal: File too large\n".to_vec(),
        },
    ));
    let ran = run_on(&command, &mut machine);
    assert_eq!(ran.status, 2, "{ran:?}");
    assert!(
        ran.out.contains(pack.rsplit_once('/').unwrap().1),
        "{ran:?}"
    );
    assert_eq!(fs::read(&pack).unwrap(), old);
    assert!(!machine.git.iter().any(|line| line.contains(" gc ")));
    machine.answers = None;
    let again = run_on(&command, &mut machine);
    assert_eq!(again.status, 0, "{again:?}");
    assert_eq!(planted.verify().status, 0);
}

// REQ-STORE-007, D96. A damaged loose file has a fixed name that a writer could reuse.
// model: Store.OnlyLeftoversAreRemoved
// model: Store.NoLeftoverStays
#[test]
fn a_file_that_is_no_object_waits_for_the_word() {
    for needed in [true, false] {
        let planted = Planted::new("sha1");
        let copy = single_transcript(&planted);
        git(&planted.store, &["repack", "-a", "-d", "-q"]);
        let path = if needed {
            copy
        } else {
            file_of(&planted.store, &"12".repeat(20))
        };
        put(&path, b"no object at all");
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.without_locks = true;
        // Stop Git before it can take away a duplicate. This isolates what repair itself removes.
        machine.refuses = Some(" gc ");
        machine.before_git = Some(Box::new(|args| assert!(!args.contains(&"--prune=now"))));
        let plain = run_on(&["repair"], &mut machine);
        assert_eq!(plain.status, 2, "{plain:?}");
        assert!(machine.git.iter().any(|cmd| cmd.contains(" gc ")));
        assert_eq!(fs::read(&path).unwrap(), b"no object at all");
        machine.before_git = None;
        machine.refuses = None;
        let ran = run_on(&["repair", "--nothing-running"], &mut machine);
        assert_eq!(ran.status, 0, "{ran:?}");
        assert!(ran.out.contains("removed 1 damaged file"), "{ran:?}");
        assert!(!fs::exists(path).unwrap());
        assert_eq!(planted.verify().status, 0);
    }
}

// REQ-STORE-007, D96 point 7. Even with --prune=never, Git itself removes a loose copy
// when the object is in a pack (Store.GcDropsIndexes). It must keep the whole transcript.
// model: Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_lockless_gc_takes_only_the_duplicate() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let copy = single_transcript(&planted);
        let other = file_of(&planted.store, &"12".repeat(20));
        git(&planted.store, &["repack", "-a", "-d", "-q"]);
        put(&copy, b"no object at all");
        put(&other, b"unrelated");
        let mut machine = Disturbed::on(Counted::new(&planted.fixture, &program).host());
        machine.without_locks = true;
        let before = copy.clone();
        machine.before_git = Some(Box::new(move |args| {
            if args.contains(&"gc") {
                assert!(args.contains(&"--prune=never"));
                assert_eq!(fs::read(&before).unwrap(), b"no object at all");
            }
        }));
        let ran = run_on(&["repair"], &mut machine);
        assert_eq!(ran.status, 0, "{program:?}: {ran:?}");
        assert!(machine.git.iter().any(|cmd| cmd.contains(" gc ")));
        assert_eq!(says(&ran, "leftovers"), "none to remove");
        assert!(!fs::exists(copy).unwrap());
        assert_eq!(fs::read(other).unwrap(), b"unrelated");
        let stored = planted.fixture.stored(&session(1));
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].as_bytes(), TRANSCRIPT);
        assert_eq!(planted.verify().status, 0);
    }
}
