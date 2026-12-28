//! `link` and `unlink`.

use std::fs;

use register_host::GitVersion;
use register_kernel::names::LEDGER_REF;

use crate::disturbed::{Disturbed, Fault};
use crate::import::EXAMPLE;
use crate::machines::watched;
use crate::make;
use crate::recorded::tombstone;
use crate::{Fixture, Footprint, copy, git, real, run_on};

const KEY: &str = "my-agent:run_42";

// REQ-LINK-009, REQ-LINK-001: what a person says, any number of times. A repeat succeeds and writes nothing, and the
// repository of the user is left alone.
#[test]
fn a_pair_is_linked_and_withdrawn_any_number_of_times() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let before = Footprint::of(&fixture.code);
        let id = fixture.id("HEAD");
        let to = format!("{KEY}  to {}  two\n", &id[..12]);
        let from = format!("{KEY}  from {}  two\n", &id[..12]);
        let steps = [
            ("link", format!("linked  {to}"), 1),
            ("link", format!("already linked  {to}"), 0),
            ("unlink", format!("withdrawn  {from}"), 1),
            ("unlink", format!("already withdrawn  {from}"), 0),
            ("link", format!("linked again  {to}"), 1),
            ("link", format!("already linked  {to}"), 0),
            ("unlink", format!("withdrawn  {from}"), 1),
            ("link", format!("linked again  {to}"), 1),
        ];
        for (command, expected, written) in steps {
            let (refs, records) = (fixture.refs(), fixture.ledger().len());
            // The branch, its commit in capitals and a name for its parent's child are the same commit.
            assert_eq!(fixture.ok(&[command, "HEAD", KEY]), expected);
            assert_eq!(fixture.ledger().len(), records + written);
            assert_eq!(fixture.refs() == refs, written == 0, "{expected}");
        }
        assert_eq!(Footprint::of(&fixture.code), before);
    }
}

// REQ-LINK-009: the void of a pair that nobody linked also covers what is observed later, and the line says so.
#[test]
fn a_withdrawal_in_advance_is_explained() {
    let fixture = Fixture::with_store("sha1");
    let out = fixture.ok(&["unlink", "HEAD", KEY]);
    assert!(
        out.starts_with("withdrawn  my-agent:run_42  from "),
        "{out}"
    );
    assert!(
        out.ends_with(
            "  (they were not linked, and nothing that is observed later will link them)\n"
        ),
        "{out}"
    );
    let json = run_on(&["unlink", "HEAD~1", KEY, "--json"], real(&fixture.code)).json();
    assert_eq!(json.get("result").unwrap().as_str(), Some("withdrawn"));
}

// REQ-LINK-003: the link to a purged session is recorded, and the person hears that there is nothing to read.
#[test]
fn a_purged_session_can_be_linked() {
    let fixture = Fixture::with_store("sha1");
    fixture.add(vec![tombstone(KEY, None)]);
    let out = fixture.ok(&["link", "HEAD", KEY]);
    assert!(out.starts_with("linked  "));
    assert!(
        out.ends_with("  (the content of the session was purged)\n"),
        "{out}"
    );
}

// REQ-LINK-003, REQ-LINK-009: by its key any session, and by its ID or the start of it one that the ledger has.
#[test]
fn a_session_is_named_by_its_key_or_its_id() {
    let fixture = Fixture::with_store("sha1");
    let id = crate::recorded::key(KEY).id().as_str().to_string();
    // Nothing is recorded yet.
    let err = fixture.refused(&["link", "HEAD", &id]);
    assert!(err.contains(&format!(
        "no session is recorded whose ID starts with '{id}'"
    )));
    fixture.imported(EXAMPLE);
    let capitals = id.to_uppercase();
    for name in [KEY, &id, &capitals, &id[..8], &id[..63]] {
        let out = fixture.ok(&["link", "HEAD", name]);
        assert!(out.contains(KEY), "{out}");
    }
    // A purged session is one that the ledger knows.
    let other = make::session(1);
    fixture.add(vec![tombstone(other.as_str(), None)]);
    let out = fixture.ok(&["link", "HEAD", &other.id().as_str()[..10]]);
    assert!(out.contains(other.as_str()), "{out}");

    let wrong = format!("{}0", &id[..62]);
    for (name, says) in [
        (&id[..7], "does not name a session"),
        ("run_42", "does not name a session"),
        ("", "does not name a session"),
        ("My-Agent:run_42", "does not name a session"),
        // Too long for a session ID, but not for an agent's own.
        (
            &format!("{id}0"),
            "no session is recorded whose ID starts with",
        ),
        (&"0".repeat(129), "does not name a session"),
        (&wrong, "no session is recorded whose ID starts with"),
    ] {
        let refs = fixture.refs();
        let err = fixture.refused(&["link", "HEAD", name]);
        assert!(
            err.contains(says) && err.contains("'gitregister sessions'"),
            "{err}"
        );
        assert_eq!(fixture.refs(), refs);
    }
}

// REQ-LINK-009: two sessions whose IDs start alike.
#[test]
fn the_start_of_two_ids_names_none_of_them() {
    let fixture = Fixture::with_store("sha1");
    // Found by trying: among some hundred thousand IDs two have the same first eight digits.
    let mut seen = std::collections::BTreeMap::new();
    let (one, two) = (0..)
        .find_map(|number: u64| {
            let start = make::session(number).id().as_str()[..8].to_string();
            Some((seen.insert(start, number)?, number))
        })
        .unwrap();
    let keys = [one, two].map(make::session);
    let start = &keys[0].id().as_str()[..8];
    assert_eq!(start, &keys[1].id().as_str()[..8]);
    fixture.add(vec![tombstone(keys[0].as_str(), None)]);
    fixture.ok(&["link", "HEAD", start]);
    fixture.add(vec![tombstone(keys[1].as_str(), None)]);
    let err = fixture.refused(&["link", "HEAD", start]);
    assert!(err.contains("the IDs of 2 sessions"), "{err}");
    for key in &keys {
        let listed = format!("{} ({})", key.as_str(), &key.id().as_str()[..12]);
        assert!(err.contains(&listed), "{err}");
    }
}

// REQ-STORE-001, ARCHITECTURE section 4.1: the first command that writes creates the store, and one that is refused does
// not.
#[test]
fn the_store_is_created_when_there_is_something_to_write() {
    let fixture = Fixture::new("sha1");
    let before = fixture.everything();
    for command in ["link", "unlink"] {
        for arguments in [["nope", KEY], ["HEAD^{tree}", KEY], ["HEAD", "nobody"]] {
            fixture.refused(&[&[command][..], &arguments].concat());
        }
        assert_eq!(fixture.everything(), before);
    }
    fixture.ok(&["link", "HEAD", KEY]);
    assert_eq!(fixture.ledger().len(), 1);
}

// REQ-LINK-009: what Git takes for a commit is one here. A whole ID needs no commit to be here.
#[test]
fn a_commit_is_named_as_in_git() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let id = fixture.id("HEAD");
        let short = &id[..12];
        for name in [
            "HEAD",
            "main",
            "v1",
            "@",
            "side~0",
            &id,
            &id.to_uppercase(),
            &id[..9],
        ] {
            let out = fixture.ok(&["link", name, KEY]);
            let is_side = name == "side~0";
            assert_eq!(
                out.contains(&format!("{short}  two\n")),
                !is_side,
                "{name}: {out}"
            );
        }
        // The ID of a tag leads to its commit.
        let tag = fixture.id("v1");
        assert_ne!(tag, id);
        assert!(fixture.ok(&["link", &tag, KEY]).contains(short));

        let absent = "ab".repeat(id.len() / 2);
        let out = fixture.ok(&["link", &absent, KEY]);
        assert_eq!(
            out,
            format!("linked  {KEY}  to {}  (not in this clone)\n", &absent[..12])
        );

        let tree = fixture.id("HEAD^{tree}");
        let other_length = "ab".repeat(if format == "sha1" { 32 } else { 20 });
        for name in [
            &tree,
            "HEAD:file",
            "nope",
            "",
            "--all",
            "-1",
            "HEAD~1..HEAD",
            &other_length,
        ] {
            let ran = fixture.run(&["link", name, KEY]);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{name}");
        }
        let err = fixture.refused(&["link", "nope", KEY]);
        assert_eq!(
            err,
            "gitregister: 'nope' names no commit of this repository. Look for it with 'git log --all --oneline'.\n"
        );
    }
}

// ARCHITECTURE section 7.3: a Git that would fetch what a partial clone lacks is not asked for a commit by its ID.
#[test]
fn an_old_git_in_a_partial_clone_is_not_asked_for_a_commit() {
    let fixture = Fixture::with_store("sha1");
    let id = fixture.id("HEAD");
    let run = |minor: u32, arguments: &[&str]| {
        let mut machine = watched(real(&fixture.code));
        machine.layout.as_mut().unwrap().git_version = GitVersion { major: 2, minor };
        let ran = run_on(arguments, &mut machine);
        let looked = machine
            .calls
            .iter()
            .any(|call| call.contains("Code: git cat-file --batch-check"));
        (ran, looked)
    };
    fixture.ok(&["link", "HEAD", KEY]);
    assert!(run(44, &["show", &id]).1, "a whole clone is asked");
    fixture.configure("remote.origin.promisor", "true");
    for minor in [44, 45] {
        let is_asked = minor == 45;
        let (ran, looked) = run(minor, &["show", &id, "--json"]);
        let json = ran.json();
        let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
        assert_eq!(commit.get("isHere").is_some(), is_asked);
        assert_eq!(commit.get("subject").is_some(), is_asked);
        assert_eq!(ran.status, 0);
        assert_eq!(looked, is_asked);
        let (ran, _) = run(minor, &["show", &id]);
        assert_eq!(
            ran.out.contains("(not looked up: "),
            !is_asked,
            "{}",
            ran.out
        );
        let (ran, _) = run(minor, &["sessions", "--path", "file"]);
        assert_eq!(ran.status, if is_asked { 0 } else { 2 });
        assert_eq!(
            ran.err.contains("this is a partial clone"),
            !is_asked,
            "{}",
            ran.err
        );
        // A range without a path needs commits only, which every partial clone has.
        assert_eq!(run(minor, &["sessions", "HEAD"]).0.status, 0);
    }
}

// REQ-STORE-007: the lock is waited for, and not for ever.
#[test]
fn a_busy_store_is_waited_for() {
    let fixture = Fixture::with_store("sha1");
    let before = fixture.everything();
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = usize::MAX;
    let ran = run_on(&["link", "HEAD", KEY], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(
        ran.err
            .ends_with("another gitregister command is running; try again.\n")
    );
    assert_eq!(fixture.everything(), fixture.and_the_sign(&before));
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 3;
    assert_eq!(run_on(&["link", "HEAD", KEY], &mut machine).status, 0);
    assert_eq!(machine.pauses, 3);
}

// REQ-STORE-007: without locks another writer can come between. The record is then planned again on what that one wrote,
// three times at most.
#[test]
fn a_ledger_that_moves_is_read_again() {
    let fixture = std::rc::Rc::new(Fixture::with_store("sha1"));
    for (times, status) in [(1, 0), (2, 0), (3, 2)] {
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = true;
        let (other, mut left) = (fixture.clone(), times);
        machine.meanwhile = Some(Box::new(move || {
            if left > 0 {
                left -= 1;
                let number = other.ledger().len() as u64;
                other.add(vec![make::link(number, 1, 0)]);
            }
        }));
        let before = fixture.ledger().len();
        let commit = format!("{times}").repeat(40);
        let ran = run_on(&["link", &commit, KEY], &mut machine);
        assert_eq!(ran.status, status, "{}", ran.err);
        let written = usize::from(status == 0);
        assert_eq!(fixture.ledger().len(), before + times + written);
        assert_eq!(ran.err.contains("changed 3 times by others"), status == 2);
    }
    // The other writer said the same thing first.
    let (other, mut is_first) = (fixture.clone(), true);
    let mut machine = Disturbed::new(&fixture.code);
    machine.without_locks = true;
    machine.meanwhile = Some(Box::new(move || {
        if std::mem::take(&mut is_first) {
            other.ok(&["link", "HEAD", KEY]);
        }
    }));
    let ran = run_on(&["link", "HEAD", KEY], &mut machine);
    assert!(ran.out.starts_with("already linked  "), "{}", ran.out);
}

// REQ-STORE-007: a command that ends at any point, and the same one again. What is left is what an undisturbed one
// leaves, with no second record.
#[test]
fn a_command_that_ends_anywhere_is_made_good_by_the_next_one() {
    // (what was done before, the command)
    let cases: [(&[&str], &str); 3] = [
        (&[], "link"),
        (&["link"], "unlink"),
        (&["link", "unlink"], "link"),
    ];
    for (before, command) in cases {
        let fixture = Fixture::with_store("sha1");
        let register = fixture.register();
        for command in before {
            fixture.ok(&[command, "HEAD", KEY]);
        }
        let start = fixture.dir.at("start");
        copy(&register, &start);
        let mut machine = Disturbed::new(&fixture.code);
        assert_eq!(run_on(&[command, "HEAD", KEY], &mut machine).status, 0);
        let expected = fixture.refs();
        let calls = machine.calls;
        assert!((8..60).contains(&calls), "{calls}");
        let every = |fault| (1..=calls).map(move |at| (at, fault));
        let within = machine.with_input.iter().map(|at| (*at, Fault::EndsWithin));
        let faults = every(Fault::Fails)
            .chain(every(Fault::EndsAfter))
            .chain(within);
        let mut was_done = Vec::new();
        for (at, fault) in faults {
            copy(&start, &register);
            let mut machine = Disturbed::new(&fixture.code);
            machine.fault = Some((at, fault));
            let ended = run_on(&[command, "HEAD", KEY], &mut machine);
            assert!([0, 2].contains(&ended.status));
            drop(machine);
            let ran = fixture.timed(&[command, "HEAD", KEY]);
            assert_eq!(ran.status, 0, "{fault:?} at {at}: {}", ran.err);
            assert_eq!(fixture.refs(), expected, "{fault:?} at {at}");
            was_done.push(ran.out.starts_with("already "));
        }
        assert!(was_done.contains(&true) && was_done.contains(&false));
    }
}

// REQ-NFR-007, REQ-STORE-001: a damaged store is not written to.
#[test]
fn a_store_that_is_no_repository_is_refused() {
    let fixture = Fixture::with_store("sha1");
    fs::remove_file(format!("{}/HEAD", fixture.store())).unwrap();
    let err = fixture.refused(&["link", "HEAD", KEY]);
    assert!(
        err.contains("is not a Git repository") && err.contains("doctor"),
        "{err}"
    );
}

// REQ-NFR-007: a ledger with records that this version cannot read may say more about the pair.
#[test]
fn a_newer_ledger_is_mentioned() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD~1", KEY]);
    let id = fixture.id("HEAD");
    fixture.plant(&[(
        &format!("links/{id}"),
        &format!("{{\"commit\":\"{id}\",\"t\":\"link\",\"v\":2}}"),
    )]);
    let out = fixture.ok(&["link", "HEAD", KEY]);
    assert_eq!(out.lines().count(), 2);
    assert!(out.contains("update to see everything"), "{out}");
    // The record of the newer version is still there.
    let paths = git(
        fixture.store(),
        &["ls-tree", "-r", "--name-only", LEDGER_REF],
    );
    assert_eq!(paths.matches(&id).count(), 2);
}
