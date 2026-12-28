//! The ten traces of the purge model (`verification/models/purge`, DECISIONS D70), each as a test: ways in which a transcript
//! stayed somewhere, or came back, while everything said finished. Four are of the rules of D65, and six of these with a note
//! that comes first and an answer of the store. The number is that of the model's report.

use std::path::Path;
use std::time::Duration;

use super::failed::noted_facts;
use super::left::is_removed;
use super::others::{by_hand, earlier};
use super::*;
use crate::disturbed::Fault;
use crate::real;

const LEDGER: &str = "refs/register/ledger";
const KEPT_LEDGER: &str = "refs/register/remotes/origin/ledger";
const KEPT: &str = "refs/kept/x";

/// The call of a purge that writes the tombstone. The register is as it was.
pub(super) fn call_of_the_tombstone(two: &Two, one: &Fixture) -> usize {
    let (register, saved) = (one.register(), one.dir.at("before-the-purge"));
    crate::copy(&register, &saved);
    let mut machine = two.machine(one);
    // The remote is not reached, so that it stays as it is.
    machine.refuses = Some("ls-remote");
    run_on(&["purge", SESSION], &mut machine);
    let mut calls = machine.git.iter().zip(&machine.of_git);
    let (_, at) = calls.find(|(line, _)| line.contains("update-ref")).unwrap();
    let at = *at;
    drop(machine);
    crate::copy(&saved, &register);
    at
}

/// Kills a purge right after its tombstone is in the ledger.
fn killed_after_the_tombstone(two: &Two, one: &Fixture) {
    let at = call_of_the_tombstone(two, one);
    let mut machine = two.machine(one);
    machine.fault = Some((at, Fault::EndsAfter));
    run_on(&["purge", SESSION], &mut machine);
    one.shows_purged();
}

/// Gives a clone a second remote that the other one does not know, with the session on it, and takes the consent away again
/// when it is not to stand.
pub(super) fn second_remote(two: &Two, one: &Fixture, has_consent: bool) -> String {
    let second = one.dir.at("second.git");
    git("/", &["init", "-q", "--bare", &second]);
    git(&one.code, &["remote", "add", "alpha", &second]);
    git(&one.code, &["push", "-q", "alpha", "main"]);
    one.ok(&["share", "alpha", "all"]);
    assert_eq!(two.run(one, &["sync", "alpha"]).status, 0);
    if !has_consent {
        one.ok(&["share", "alpha", "none"]);
    }
    assert!(has_session(&second));
    second
}

/// Whether a repository has the ref of the session.
pub(super) fn has_session(repository: &str) -> bool {
    let name = crate::sync::session_name(SESSION);
    !git(repository, &["for-each-ref", &name]).is_empty()
}

fn names(one: &Fixture) -> Vec<String> {
    let waits = one.waits(SESSION).into_iter();
    waits.map(|(remote, _)| remote).collect()
}

/// What can keep an earlier commit of the session and is no ref.
fn keeps_an_earlier_commit(two: &Two, one: &Fixture, what: &str) {
    let store = one.store();
    if what == "a pack" {
        git(&store, &["repack", "-q", "-a", "-d"]);
        for entry in fs::read_dir(format!("{store}/objects/pack")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().unwrap() == "pack" {
                fs::write(path.with_extension("promisor"), "").unwrap();
            }
        }
        earlier(two, one);
        return;
    }
    let before = earlier(two, one);
    if what == "HEAD" {
        by_hand(one, &["update-ref", "--no-deref", "HEAD", &before]);
        return;
    }
    by_hand(one, &["update-ref", "--create-reflog", KEPT, &before]);
    // The ref itself names only what refs of gitregister reach too.
    by_hand(one, &["update-ref", "--create-reflog", KEPT, LEDGER]);
    // The Git of the tests writes a time of long ago, and an entry as old as that goes when the store is packed.
    let log = format!("{}/logs/{KEPT}", one.store());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let entries = fs::read_to_string(&log).unwrap();
    let recent = entries.replace("1700000000", &now.unwrap().as_secs().to_string());
    assert_ne!(recent, entries);
    fs::write(&log, recent).unwrap();
}

fn lets_go(one: &Fixture, what: &str) {
    let store = one.store();
    match what {
        "HEAD" => fs::write(format!("{store}/HEAD"), "ref: refs/heads/main\n").unwrap(),
        "a reflog" => fs::remove_file(format!("{store}/logs/{KEPT}")).unwrap(),
        _ => {
            for entry in fs::read_dir(format!("{store}/objects/pack")).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().unwrap() == "promisor" {
                    fs::remove_file(path).unwrap();
                }
            }
        }
    }
}

// REQ-PRIV-002: trace 1 of D65. The commits that a ref named are gone and no ref of somebody else is there. Something that is no
// ref holds an earlier state of the session.
// model: Purge.FinishedHereIsGoneHere, Purge.WhatIsHeldIsSaid
#[test]
fn d65_1_what_no_ref_holds_is_not_called_gone() {
    for git_program in gits() {
        for what in ["HEAD", "a reflog", "a pack"] {
            let two = Two::with_session("all", git_program.clone());
            let one = &two.a;
            keeps_an_earlier_commit(&two, one, what);
            for _ in 0..2 {
                let done = two.run(one, &["purge", SESSION, "--json"]);
                assert_eq!(done.status, 2, "{what} {done:?}");
                let done = of(&done, SESSION);
                assert!(!is_removed(&done) && one.holds(MARKER), "{what}");
                let word = match what {
                    "HEAD" => "HEAD",
                    "a reflog" => "logs/refs/kept/x",
                    _ => ".promisor",
                };
                let error = text(&done, "error");
                assert!(error.contains(word), "{what}: {error}");
                assert_eq!(one.status_here(), 1, "{what}");
            }
            lets_go(one, what);
            assert_eq!(two.run(one, &["fetch"]).status, 0, "{what}");
            one.is_rid();
        }
    }
}

// REQ-PRIV-002: trace 2 of D65. The clone has the records and a state file and no ref, so there is no commit to ask for. The
// state file cannot be removed, and the only remote gets done.
// model: Purge.FinishedHereIsGoneHere
#[test]
fn d65_2_a_state_file_that_stays_is_remembered_without_a_ref() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    let id = key(SESSION).id().as_str().to_string();
    let format = "--format=%(refname)";
    let refs = by_hand(one, &["for-each-ref", format, "refs/register"]);
    for name in refs.lines().filter(|name| name.ends_with(&id)) {
        by_hand(one, &["update-ref", "-d", name]);
    }
    let path = noted_facts(one);
    let mut machine = two.machine(one);
    machine.keeps = Some("state/facts/");
    let done = purge_on(&mut machine, SESSION, 2);
    assert_eq!(results(&done), ended("origin", "done"));
    assert!(fs::exists(&path).unwrap());
    assert_eq!(one.status_here(), 1);
    assert_eq!(two.run(one, &["fetch"]).status, 0);
    assert!(!fs::exists(&path).unwrap());
    one.is_rid();
}

// REQ-PRIV-002, REQ-STORE-007: trace 3 of D65. The clone has only the ledger, so a purge that is killed after its tombstone
// leaves no ref that anybody could find. The remote has the transcript, and nothing is shared with it.
// model: Purge.OwedIsRemembered, Purge.WhatStaysThereIsSaid
#[test]
fn d65_3_a_purge_that_was_killed_in_a_clone_without_the_transcript_goes_on() {
    for command in ["fetch", "sync"] {
        let two = Two::new(gits()[0].clone());
        two.b.ok(&["share", "origin", "all"]);
        two.b.did(SESSION, MARKER, 1, "HEAD");
        two.sync(&two.b, &[], 0);
        let one = &two.a;
        one.ok(&["fetch", "origin"]);
        assert!(one.led_to().is_empty() && two.has_marker());
        killed_after_the_tombstone(&two, one);
        assert_eq!(two.run(one, &[command]).status, 0);
        if command == "fetch" {
            assert_eq!(names(one), ["origin"]);
            assert_eq!(two.run(one, &["sync"]).status, 0);
        }
        assert!(!two.has_marker() && two.tombstones().len() == 1);
        assert_eq!(names(one), [""; 0]);
    }
}

// REQ-PRIV-002, REQ-STORE-003: trace 4 of D65. A `fetch` has looked at the remote when a purge of the same clone is killed after
// its tombstone, and goes on.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn d65_4_a_fetch_that_crosses_a_killed_purge_keeps_its_remotes() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    let second = second_remote(&two, one, true);
    let at = call_of_the_tombstone(&two, one);
    let code = one.code.clone();
    let mut machine = two.machine(one);
    let mut is_first = true;
    machine.before_lock = Some(Box::new(move || {
        if std::mem::take(&mut is_first) {
            let mut other = Disturbed::new(&code);
            other.fault = Some((at, Fault::EndsAfter));
            run_on(&["purge", SESSION], &mut other);
        }
    }));
    run_on(&["fetch", "origin"], &mut machine);
    drop(machine);
    one.shows_purged();
    assert!(two.has_marker() && has_session(&second));
    assert_eq!(names(one), ["alpha", "origin"]);
    assert_eq!(two.run(one, &["sync"]).status, 0);
    assert!(!two.has_marker() && !has_session(&second));
    one.is_rid();
}

/// Two clones that know the session from the ledger of the remote, which has no transcript. `sharing` has it and may send it now.
pub(super) fn about_to_send(sharing_is_a: bool) -> Two {
    let two = Two::sharing("ledger", gits()[0].clone());
    let (one, other) = match sharing_is_a {
        true => (&two.a, &two.b),
        false => (&two.b, &two.a),
    };
    one.did(SESSION, MARKER, 1, "HEAD");
    two.sync(one, &[], 0);
    two.sync(other, &[], 0);
    one.ok(&["share", "origin", "all"]);
    two
}

// REQ-PRIV-002: trace 1 of two clones. The purge has looked at the remote and saw no ref of the session. Another clone, which
// merged the same ledger, sends the transcript, and then the tombstone is taken: the ledger has not moved.
// model: Purge.DoneThereIsGoneThere
#[test]
fn abc_1_a_transcript_that_crosses_the_tombstone_goes() {
    let two = about_to_send(false);
    let mut machine = two.machine(&two.a);
    let b = two.b.code.clone();
    let mut imports = 0;
    machine.meanwhile = Some(Box::new(move || {
        imports += 1;
        // The first is the tombstone here, and the second the commit for the remote.
        if imports == 2 {
            let ran = run_on(&["sync", "origin"], &mut Disturbed::new(&b));
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
    }));
    let done = purge_on(&mut machine, SESSION, 0);
    drop(machine);
    assert_eq!(results(&done), ended("origin", "done"));
    assert_eq!(two.tombstones().len(), 1);
    assert!(!has_session(&two.remote));
}

/// Waits for a file that another program makes.
pub(super) fn waits_for(path: &str) {
    let start = std::time::Instant::now();
    while !Path::new(path).exists() {
        assert!(start.elapsed() < crate::PATIENCE, "{path} never came");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs a purge to its end while the remote is taking the transcript that a `sync` of the same clone sends. The person can end
/// the consent with it.
pub(super) fn sync_crossed_by_purge(
    two: &Two,
    one: &Fixture,
    machine: &mut Disturbed,
    is_withdrawn: bool,
) -> Ran {
    let code = one.code.clone();
    sync_crossed_by(two, one, machine, move || {
        let purge = run_on(&["purge", SESSION], real(&code));
        assert_eq!(purge.status, 0, "{}", purge.err);
        if is_withdrawn {
            run_on(&["share", "origin", "none"], real(&code));
        }
    })
}

/// The same for whatever others do meanwhile. While there is a file `refuses` the remote takes no transcript, and with a file
/// `refuses-once` it refuses one before that.
pub(super) fn sync_crossed_by(
    two: &Two,
    one: &Fixture,
    machine: &mut Disturbed,
    others: impl FnOnce() + Send + 'static,
) -> Ran {
    crossed_at(
        "refs/register/*",
        two,
        one,
        &["sync", "origin"],
        machine,
        others,
    )
}

/// The same for any command, while the remote takes the first ref of these names.
pub(super) fn crossed_at(
    names: &str,
    two: &Two,
    one: &Fixture,
    command: &[&str],
    machine: &mut Disturbed,
    others: impl FnOnce() + Send + 'static,
) -> Ran {
    let (at_work, go_on) = (one.dir.at("at-work"), one.dir.at("go-on"));
    let (refuses, once) = (one.dir.at("refuses"), one.dir.at("refuses-once"));
    // Only the first of them waits: the purge can have something to do with that ref too.
    two.hook(
        "update",
        &format!(
            "case \"$1\" in refs/register/sessions/*) ! rm '{once}' 2>/dev/null || exit 1;; esac; case \"$1\" in {names}) if mkdir '{at_work}' 2>/dev/null; then {waits}; fi;; esac; case \"$1\" in refs/register/sessions/*) ! test -e '{refuses}';; esac",
            waits = hook_waits(&go_on),
        ),
    );
    let others = std::thread::spawn(move || {
        waits_for(&at_work);
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(others));
        // Otherwise the remote would wait until it gives up.
        fs::write(go_on, "").unwrap();
        ended.unwrap();
    });
    let ran = run_on(command, machine);
    others.join().unwrap();
    ran
}

// REQ-PRIV-002: trace 2 of two clones. The clone's own `sync` is sending when a purge in it runs to its end: somebody pushes, sees
// the secret, and purges while the automatic sync is still at work.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn abc_2_the_sender_asks_after_its_push() {
    for is_withdrawn in [false, true] {
        let two = about_to_send(true);
        let one = &two.a;
        let ran = sync_crossed_by_purge(&two, one, &mut two.machine(one), is_withdrawn);
        assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
        assert_eq!(two.tombstones().len(), 1);
        if is_withdrawn {
            // Nothing is sent there any more, a deletion that nobody ordered neither. That it waits is remembered and said.
            assert!(has_session(&two.remote));
            assert_eq!((ran.status, names(one)), (2, vec!["origin".to_string()]));
            assert!(ran.err.contains("'gitregister purge codex:1'"), "{ran:?}");
            two.purge(one, 0);
        } else {
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
        assert!(!has_session(&two.remote));
        one.is_rid_of_all();
    }
}

impl Fixture {
    /// Checks that nothing is left of the only session here.
    pub(super) fn is_rid_of_all(&self) {
        assert!(!self.holds(MARKER) && self.led_to().is_empty());
        assert_eq!(self.names("state/purging"), [""; 0]);
        assert_eq!(self.status_here(), 0);
    }
}

// REQ-PRIV-002: trace 3 of two clones. The clone that receives the tombstone has used another remote too, which the purging one
// does not know.
// model: Purge.FinishedEverywhereIsNowhere
#[test]
fn abc_3_a_remote_that_only_the_receiver_knows_is_remembered() {
    for has_consent in [true, false] {
        let two = Two::with_session("all", gits()[0].clone());
        let one = &two.b;
        let second = second_remote(&two, one, has_consent);
        two.purge(&two.a, 0);
        assert_eq!(two.run(one, &["fetch", "origin"]).status, 0);
        assert!(!one.holds(MARKER) && has_session(&second));
        assert_eq!(names(one), ["alpha"]);
        let ran = two.run(one, &["sync", "alpha"]);
        if has_consent {
            assert_eq!(ran.status, 0, "{}", ran.err);
        } else {
            assert_eq!(ran.status, 2);
            assert!(ran.err.contains("'gitregister purge codex:1'"), "{ran:?}");
            assert!(has_session(&second) && names(one) == ["alpha"]);
            two.purge(one, 0);
        }
        assert!(!has_session(&second));
        one.is_rid();
    }
}

// REQ-PRIV-002: trace 4 of two clones. The push of a clone lands after the last look of the one that purges. It learns of the
// purge by a `fetch`, which sends nothing.
// model: Purge.FinishedEverywhereIsNowhere, Purge.WhatStaysThereIsSaid
#[test]
fn abc_4_a_clone_that_sent_it_late_remembers_the_remote() {
    let two = about_to_send(false);
    let a = two.a.code.clone();
    let mut machine = two.machine(&two.b);
    let mut reads = 0;
    // The consent is read once at the start, and once before the only push, that of the transcript.
    machine.after_read = Some(Box::new(move |path| {
        reads += usize::from(path.ends_with("/consent"));
        if path.ends_with("/consent") && reads == 2 {
            purge_on(&mut Disturbed::new(&a), SESSION, 0);
        }
    }));
    two.sync_on(&mut machine, &[], 0);
    drop(machine);
    assert!(has_session(&two.remote), "the test did not come in between");
    assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
    assert!(!two.b.holds(MARKER) && has_session(&two.remote));
    assert_eq!(names(&two.b), ["origin"]);
    assert_eq!(two.run(&two.b, &["sync"]).status, 0);
    assert!(!has_session(&two.remote));
    two.b.is_rid_of_all();
}

// REQ-PRIV-002, REQ-STORE-003: trace 5 of two clones. A `sync` has read the ledger and fetches the transcript of the remote; a purge
// in the same clone comes before one of its holds of the lock. The remote refuses the deletion, so the ref is still there.
// model: Purge.PurgedStaysAway
#[test]
fn abc_5_nothing_comes_back_with_a_fetch_that_crosses_the_purge() {
    let two = Two::sharing("all", gits()[0].clone());
    let one = &two.a;
    // Only a transcript of a session that this clone captured too is fetched. Its own is there, so that nothing is pushed.
    one.did(SESSION, &format!("{MARKER} of a"), 2, "HEAD");
    two.sync(one, &[], 0);
    two.b.did(SESSION, &format!("{MARKER} of b"), 1, "HEAD");
    two.sync(&two.b, &[], 0);
    one.ok(&["fetch"]);
    assert!(!one.holds(&format!("{MARKER} of b")));
    let saved = [
        (one.register(), one.dir.at("saved")),
        (two.remote.clone(), one.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    let mut machine = two.machine(one);
    two.sync_on(&mut machine, &[], 0);
    let locks = machine.locked;
    drop(machine);
    assert!(locks > 1 && one.holds(&format!("{MARKER} of b")));
    for number in 1..=locks {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let hook = format!("{}/hooks/pre-receive", two.remote);
        one.script(&hook, "exit 1");
        let code = one.code.clone();
        let mut machine = two.machine(one);
        let mut asked = 0;
        machine.before_lock = Some(Box::new(move || {
            asked += 1;
            if asked == number {
                let ran = run_on(&["purge", SESSION], &mut Disturbed::new(&code));
                assert_eq!(ran.status, 2);
            }
        }));
        run_on(&["sync", "origin"], &mut machine);
        drop(machine);
        one.shows_purged();
        assert!(!one.holds(MARKER), "lock {number}");
        assert!(one.led_to().is_empty(), "lock {number}");
        assert_eq!(names(one), ["origin"], "lock {number}");
        fs::remove_file(hook).unwrap();
        assert_eq!(two.run(one, &["sync"]).status, 0);
        assert!(!has_session(&two.remote));
    }
}

// REQ-PRIV-002, REQ-STORE-007: trace 6 of two clones. A `fetch` is killed while Git moves the refs of its first transaction. Git
// moves them one after another in an order that it does not promise (DECISIONS D29), so when one transaction has both ledgers the
// one of this clone can have moved alone. The person purges then.
// model: Purge.OwedIsRemembered
#[test]
fn abc_6_a_merge_that_was_killed_halfway_leaves_the_remote_known() {
    let two = Two::sharing("all", gits()[0].clone());
    two.b.did(SESSION, MARKER, 1, "HEAD");
    two.sync(&two.b, &[], 0);
    let one = &two.a;
    let (register, saved) = (one.register(), one.dir.at("saved"));
    crate::copy(&register, &saved);
    let mut machine = two.machine(one);
    assert_eq!(run_on(&["fetch"], &mut machine).status, 0);
    let mut calls = machine.git.iter().zip(&machine.of_git);
    let (_, at) = calls.find(|(line, _)| line.contains("update-ref")).unwrap();
    let at = *at;
    drop(machine);
    crate::copy(&saved, &register);
    let mut machine = two.machine(one);
    machine.fault = Some((at, Fault::EndsAfter));
    run_on(&["fetch"], &mut machine);
    drop(machine);
    let has = |name: &str| !by_hand(one, &["for-each-ref", name]).is_empty();
    if has(LEDGER) && has(KEPT_LEDGER) {
        by_hand(one, &["update-ref", "-d", KEPT_LEDGER]);
    }
    let done = purge_after_a_cut_merge(&mut two.machine(one), SESSION);
    assert_eq!(results(&done), ended("origin", "done"));
    assert!(!has_session(&two.remote));
}
