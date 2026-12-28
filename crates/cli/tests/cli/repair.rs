//! `repair`: what it puts right, what it leaves and says, and that a second one has nothing to do.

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

/// Leaves everything that a killed writer can leave, with and without Git's own names for it.
fn leave_everything(store: &str) {
    for (path, _) in LEFTOVERS {
        leave(store, path);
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

        let ran = repairs(&planted.fixture, &["repair"]);
        let removed = "removed 1 temporary ref, 6 locks, 1 crash report, 4 unfinished files, 1 unfinished signature";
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
    let (_, command) = remains.split_once("run '").unwrap();
    let (command, _) = command.split_once("' and import").unwrap();
    let done = std::process::Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", command])
        .status();
    assert!(done.unwrap().success(), "{command}");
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
// repair have the other calls.
#[test]
fn a_failure_is_never_shown_as_done() {
    let mut planted = Planted::new("sha1");
    half_done(&mut planted, 1);
    git(&planted.store, &["gc", "--quiet"]);
    let register = planted.fixture.register();
    let start = planted.fixture.dir.at("start");
    copy(&register, &start);
    let mut machine = Disturbed::new(&planted.fixture.code);
    assert_eq!(run_on(&["repair"], &mut machine).status, 0);
    let calls = std::mem::take(&mut machine.of_git);
    drop(machine);
    assert!(calls.len() > 10);
    for at in calls {
        copy(&start, &register);
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.fault = Some((at, Fault::Fails));
        let ran = run_on(&["repair"], &mut machine);
        assert!(machine.failed_git && ran.status == 2, "{at}: {}", ran.out);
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

// REQ-INST-006, DECISIONS D35: a ref that keeps Git from making one of the register is named, and goes on the word of a
// person.
#[test]
fn a_ref_in_the_way_goes_only_on_the_word_of_a_person() {
    let planted = Planted::new("sha1");
    let name = "refs/register/sessions/cd";
    plant::point(
        &planted.store,
        name,
        &plant::object(&planted.store, "blob", b"x"),
    );
    let ran = planted.fixture.run(&["repair"]);
    assert_eq!((ran.status, says(&ran, "leftovers")), (2, "none to remove"));
    assert!(
        remains(&ran)[0].starts_with(&format!("{name} is in the way")),
        "{}",
        ran.out
    );
    let ran = repairs(&planted.fixture, &["repair", "--nothing-running"]);
    assert_eq!(says(&ran, "leftovers"), "removed 1 ref in the way");
}

// REQ-INST-006, DECISIONS D35: refs under `refs/register/tmp/` that this version did not make. They stay and are mentioned,
// until a person says that nothing else is at work.
#[test]
fn strange_refs_go_only_on_the_word_of_a_person() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let blob = plant::object(&store, "blob", b"x");
    let names = ["refs/register/tmp/a/b", "refs/register/tmp/1-2-3/other/x"];
    for name in names {
        plant::point(&store, name, &blob);
    }
    let ran = fixture.run(&["repair"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let line = says(&ran, "leftovers");
    assert!(
        line.starts_with(
            "none to remove; 2 refs under refs/register/tmp/ not made by this version left"
        ),
        "{line}"
    );
    assert!(
        line.ends_with("run 'gitregister repair --nothing-running'"),
        "{line}"
    );
    assert_eq!(fixture.refs().lines().count(), 2);
    let ran = repairs(&fixture, &["repair", "--nothing-running"]);
    assert!(
        says(&ran, "leftovers").starts_with("removed 2 strange refs"),
        "{}",
        ran.out
    );
    assert_eq!(fixture.refs(), "");
}

// REQ-INST-006, DECISIONS D35: a name that no file can have on some file systems. Either Git removes it, or the advice that is
// given does.
#[test]
fn a_ref_whose_name_is_not_text_goes_or_the_way_out_is_named() {
    let planted = Planted::new("sha1");
    let blob = plant::object(&planted.store, "blob", b"x");
    plant::point_packed(&planted.store, b"refs/register/tmp/a\xff", &blob);
    let ran = planted.fixture.run(&["repair", "--nothing-running"]);
    let packed = format!("{}/packed-refs", planted.store);
    if ran.status != 0 {
        let [remains] = remains(&ran)[..] else {
            panic!("{}", ran.out)
        };
        assert!(
            remains.contains("take the lines with refs/register/tmp/ out of the file"),
            "{remains}"
        );
        assert!(remains.ends_with(&format!("{packed:?}")), "{remains}");
        let lines = fs::read(&packed).unwrap();
        let lines = lines.split_inclusive(|byte| *byte == b'\n');
        let own = b"refs/register/tmp/";
        let kept = lines.filter(|line| !line.windows(own.len()).any(|part| part == own));
        let kept: Vec<u8> = kept.flatten().copied().collect();
        fs::write(&packed, kept).unwrap();
    }
    assert_eq!(
        planted.fixture.run(&["repair", "--nothing-running"]).status,
        0
    );
    assert_eq!(planted.fixture.refs().lines().count(), 3);
    assert_eq!(planted.verify().status, 0);
}

// REQ-INST-006, DECISIONS D35: where there are no locks, somebody else can be at work, and only what is old goes. What stays
// is named with the command that removes it.
#[test]
fn without_locks_what_is_young_stays_until_a_person_says_that_nothing_is_running() {
    let planted = Planted::new("sha1");
    leave_everything(&planted.store);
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
    let what = "1 temporary ref, 6 locks, 1 crash report, 4 unfinished files, 1 unfinished signature from the last hour";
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
    let removed = "removed 1 temporary ref, 6 locks, 1 crash report, 4 unfinished files, 1 unfinished signature";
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

/// Stops a repair of what is in the register now at some of its calls, and lets another one follow. Gives how many calls
/// there are.
fn stop_everywhere(fixture: &Fixture, arguments: &[&str], is_tried: impl Fn(usize, usize) -> bool) {
    let register = fixture.register();
    let start = fixture.dir.at("start");
    copy(&register, &start);
    let mut machine = Disturbed::new(&fixture.code);
    let ran = run_on(arguments, &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let (calls, with_input) = (machine.calls, machine.with_input.clone());
    // What ends after any other call has the disk of what ends after the call before it.
    let changes = std::mem::take(&mut machine.changes);
    drop(machine);
    let expected = left(fixture);
    let every = |fault| (1..=calls).map(move |at| (at, fault));
    let within = with_input.iter().map(|at| (*at, Fault::EndsWithin));
    let faults = every(Fault::Fails)
        .chain(every(Fault::EndsAfter).filter(|(at, _)| changes.contains(at)))
        .chain(within);
    let mut seen = BTreeSet::new();
    for (at, fault) in faults.filter(|(at, _)| is_tried(*at, calls)) {
        copy(&start, &register);
        let mut machine = Disturbed::new(&fixture.code);
        machine.fault = Some((at, fault));
        let ended = run_on(arguments, &mut machine);
        assert!([0, 2].contains(&ended.status));
        let is_hidden = machine.failed_git && ended.status == 0;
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
        assert_eq!(ran.status, 0, "{fault:?} at {at}: {}", ran.out);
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
    stop_everywhere(&planted.fixture, &["repair"], |_, _| true);
}

// REQ-STORE-007, REQ-INST-006: the same with what only a person can have removed, and with the other half of a capture.
#[test]
fn a_repair_on_the_word_of_a_person_that_ends_anywhere_is_finished_by_the_next_one() {
    let planted = in_disorder("sha256");
    let name = session_ref(session(2).id().as_str()).unwrap();
    fs::remove_file(format!("{}/{name}", planted.store)).unwrap();
    let blob = plant::object(&planted.store, "blob", b"x");
    let in_the_way = format!("{name}/x");
    for name in [
        "refs/register/tmp/a/b",
        "refs/register/ledgers",
        &in_the_way,
    ] {
        plant::point(&planted.store, name, &blob);
    }
    let arguments = ["repair", "--nothing-running"];
    stop_everywhere(&planted.fixture, &arguments, |_, _| true);
    let refs = planted.fixture.refs();
    assert!(
        refs.contains("refs/register/ledgers"),
        "a ref that is in no way: {refs}"
    );
    assert!(!refs.contains("/x") && !refs.contains("/tmp/"), "{refs}");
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
// it do the same as without the objects, which another test shows, and the one after it gives the lock back, which changes
// no file. A Git that is killed within it has a test of its own.
#[test]
fn a_repair_of_many_single_objects_that_ends_anywhere_is_finished_by_the_next_one() {
    let planted = Planted::new("sha1");
    add_loose(&planted.fixture, 10_000);
    stop_everywhere(&planted.fixture, &["repair"], |at, calls| at + 1 == calls);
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

// REQ-STORE-007, DECISIONS D31: a Git that was killed while it packed, at different times. The next repair finishes it.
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
        let ran = planted.fixture.run(&["repair"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(planted.fixture.refs(), refs);
        assert_eq!(left(&planted.fixture).2, objects);
        assert_eq!(planted.verify().status, 0);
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

// REQ-INST-006, ARCHITECTURE section 5.1: the files of a killed `git gc`, each of which makes the next one refuse. `repair`
// removes them and packs. Without locks it does so on the word of a person.
#[test]
fn after_a_killed_gc_the_store_is_packed_again() {
    // As Git writes it. Of a process on another machine it cannot know whether it is alive, so it refuses.
    let pid = "1 another-machine";
    let part = "objects/pack/.tmp-7-pack-1.pack";
    for (path, content) in [("gc.pid", pid.as_bytes()), ("gc.pid.lock", b"")] {
        let planted = Planted::new("sha1");
        let leave = || {
            write(&format!("{}/{path}", planted.store), content);
            write(&format!("{}/{part}", planted.store), b"PACK");
        };
        let gc = || {
            std::process::Command::new("git")
                .envs([crate::support::ceiling()])
                .args(["-C", &planted.store, "gc", "--quiet"])
                .output()
                .unwrap()
        };
        leave();
        assert!(!gc().status.success(), "{path} stops no gc");
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&planted.fixture.code);
            machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
            machine.without_locks = true;
            run_on(arguments, &mut machine)
        };
        let ran = run(&["repair"]);
        assert_eq!((ran.status, says(&ran, "packing")), (2, "not done"));
        assert!(
            remains(&ran)[0].starts_with("1 lock, 1 unfinished file from"),
            "{}",
            ran.out
        );
        let ran = run(&["repair", "--nothing-running"]);
        assert_eq!(ran.status, 0, "{}", ran.out);
        assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);

        plant::object(&planted.store, "blob", b"another");
        leave();
        let ran = repairs(&planted.fixture, &["repair"]);
        assert_eq!(says(&ran, "leftovers"), "removed 1 lock, 1 unfinished file");
        assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
        assert!(gc().status.success());
    }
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
    let newer = br#"{"decided":[],"events":{},"t":"tried","v":2}"#;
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

// REQ-INST-006, DECISIONS D41: what drains leave in `state/drains` where there are no locks goes by age, as a drain would
// remove it, and else on the word of a person. What is left is counted, with the age of the oldest.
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
        run_on(arguments, &mut machine)
    };
    // An empty directory says nothing.
    fs::create_dir_all(&directory).unwrap();
    assert_eq!(run(&["repair"]).out, NOTHING);

    leave(&of_a_drain(300), 2);
    let ran = run(&["repair"]);
    assert_eq!((ran.status, says(&ran, "leftovers")), (2, "none to remove"));
    let alone = "when no other gitregister or Git command is at work in this repository, run 'gitregister repair --nothing-running'";
    let rest = "one that was killed keeps others from working for an hour";
    let one = format!("1 drain that state/drains says is running, for 5 min; {rest}; {alone}");
    assert_eq!(remains(&ran), [one]);
    // `status` means the same drains.
    let running = |machine: Ran| {
        let drain = machine.json().get("drain").cloned().unwrap();
        drain.get("runningSeconds").and_then(Json::as_u64)
    };
    assert_eq!(running(run(&["status", "--json"])), Some(300));
    let oldest = of_a_drain(3_540);
    leave(&oldest, 7_000);
    leave("of nobody", 0);
    // Not a file of a drain, and not a file.
    fs::create_dir(format!("{directory}/directory")).unwrap();
    let before = fixture.everything();
    let ran = run(&["repair"]);
    let three = format!(
        "3 drains that state/drains says are running, the oldest for 59 min; {rest}; {alone}"
    );
    assert_eq!((ran.status, remains(&ran)), (2, vec![&*three]));
    assert!(fixture.everything() == before);
    // These keep no drain from working any more.
    leave(&of_a_drain(3_601), 0);
    leave("of somebody", 3_601);
    let ran = run(&["repair"]);
    assert_eq!(says(&ran, "leftovers"), "removed 2 notes of drains");
    assert_eq!((ran.status, remains(&ran)), (2, vec![&*three]));
    assert!(fixture.everything() == before);

    // One that cannot be removed is named, and the others go.
    let mut machine = Disturbed::new(&fixture.code);
    machine.now = now * 1_000_000_000;
    machine.keeps = Some(oldest.clone().leak());
    let ran = run_on(&["repair", "--nothing-running"], &mut machine);
    drop(machine);
    assert_eq!(
        (ran.status, says(&ran, "leftovers")),
        (2, "removed 2 notes of drains")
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
    assert_eq!(fixture.names("state/drains"), ["directory"]);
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
