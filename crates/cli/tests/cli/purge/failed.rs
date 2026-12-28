//! A removal in which something went wrong is not finished, whatever became of the commits (ARCHITECTURE section 5.6).

use super::left::is_removed;
use super::*;

const COMMANDS: [&[&str]; 3] = [&["purge", SESSION], &["sync"], &["fetch"]];

/// Writes a state file with text of the session, as a capture does, and gives its path.
pub(super) fn noted_facts(one: &Fixture) -> String {
    let id = key(SESSION).id().as_str().to_string();
    let path = format!("{}/state/facts/{id}", one.register());
    crate::write(&path, MARKER.as_bytes());
    path
}

/// Checks what every output says when no commit of the session is left and something may be.
#[track_caller]
fn says_not_known(ran: &Ran) {
    assert_eq!(ran.status, 2);
    let all = format!("{}{}", ran.out, ran.err);
    assert!(!all.contains("still in"), "{all}");
    assert!(
        !all.contains("removed from this clone") && !all.contains(MARKER),
        "{all}"
    );
}

// REQ-PRIV-002: a state file stays while the store loses everything. The list stays, so whichever command is next removes the
// file, says it again when it cannot, and is done only when it could.
#[test]
fn a_list_stays_until_nothing_goes_wrong() {
    for last in COMMANDS {
        let two = Two::with_session("all", gits()[0].clone());
        let (one, path) = (&two.a, noted_facts(&two.a));
        let stays = || {
            let mut machine = two.machine(one);
            machine.keeps = Some("state/facts/");
            machine
        };
        let ran = run_on(&["purge", SESSION], &mut stays());
        says_not_known(&ran);
        assert!(
            ran.err.contains(&path) && ran.out.contains("not known to be gone"),
            "{ran:?}"
        );
        assert!(!one.holds(MARKER));
        let ran = run_on(last, &mut stays());
        says_not_known(&ran);
        assert!(ran.err.contains(&path), "{ran:?}");
        if last[0] != "purge" {
            let words = "codex:1 is purged, and it is not known that all of its content is gone from this clone: 'gitregister purge codex:1' says why.";
            assert!(ran.err.contains(words), "{}", ran.err);
        }
        assert_eq!((one.is_open_here(), one.status_here()), (true, 1));
        assert!(fs::exists(&path).unwrap());

        assert_eq!(two.run(one, last).status, 0);
        assert!(!fs::exists(&path).unwrap());
        one.is_rid();
    }
}

// REQ-PRIV-002: the same in a clone that receives the tombstone. It does not count the session as removed.
#[test]
fn a_receiving_clone_keeps_the_list_too() {
    for last in [&["fetch"][..], &["sync"], &["purge", SESSION]] {
        let two = Two::with_session("all", gits()[0].clone());
        two.purge(&two.a, 0);
        let (one, path) = (&two.b, noted_facts(&two.b));
        for _ in 0..2 {
            let mut machine = two.machine(one);
            machine.keeps = Some("state/facts/");
            let ran = run_on(&["fetch"], &mut machine);
            says_not_known(&ran);
            assert!(
                ran.err.contains(&path) && !ran.out.contains("removed here"),
                "{ran:?}"
            );
            assert!(!one.holds(MARKER));
            assert!(one.is_open_here());
        }
        assert_eq!(two.run(one, last).status, 0, "{last:?}");
        assert!(!fs::exists(&path).unwrap());
        assert_eq!(two.run(one, &["fetch"]).status, 0);
        one.is_rid();
    }
}

/// Puts every object of the store into a file of its own.
fn unpacks(one: &Fixture) {
    let script = format!(
        "cd '{}/objects' && mkdir ../packs && mv pack/* ../packs/ && for pack in ../packs/*.pack; do git unpack-objects -q < $pack || exit 1; done && rm -r ../packs",
        one.store()
    );
    let mut shell = Command::new("sh");
    let done = shell
        .args(["-c", &script])
        .envs([crate::support::ceiling()])
        .status();
    assert!(done.unwrap().success());
}

// REQ-PRIV-002: Git removed the commits and not the transcripts. Nobody takes the commits for the whole.
#[test]
fn objects_that_went_by_half_are_removed_again() {
    for git_program in gits() {
        for last in COMMANDS {
            let two = Two::with_session("all", git_program.clone());
            let (one, all) = (&two.a, two.a.led_to());
            let refuses = || {
                let mut machine = two.machine(one);
                machine.refuses = Some(" gc ");
                machine
            };
            purge_on(&mut refuses(), SESSION, 2);
            unpacks(one);
            for commit in &all {
                let (directory, name) = commit.split_at(2);
                fs::remove_file(format!("{}/objects/{directory}/{name}", one.store())).unwrap();
            }
            assert!(one.holds(MARKER));
            says_not_known(&run_on(last, &mut refuses()));
            assert!(one.is_open_here());
            let done = purge_on(&mut refuses(), SESSION, 2);
            assert!(!is_removed(&done));

            assert_eq!(two.run(one, last).status, 0);
            one.is_rid();
        }
    }
}

// REQ-PRIV-002: no remote is enabled, so nobody but the redo itself can say that a ref did not go, or an object.
#[test]
fn what_the_redo_could_not_do_is_said() {
    for command in ["sync", "fetch"] {
        for refused in ["update-ref", " gc "] {
            let one = Fixture::with_store("sha1");
            one.did(SESSION, MARKER, 1, "HEAD");
            one.add(vec![crate::recorded::tombstone(SESSION, None)]);
            let mut machine = Disturbed::new(&one.code);
            machine.refuses = Some(refused);
            let ran = run_on(&[command], &mut machine);
            assert!(
                ran.status == 2 && ran.err.contains("was ended by signal 9"),
                "{ran:?}"
            );
            assert_eq!(one.run(&[command]).status, 0);
            assert!(!one.holds(MARKER));
        }
    }
}

// REQ-PRIV-002: one session goes and another does not. Neither is called gone, because the objects are of the whole store.
#[test]
fn what_goes_wrong_for_one_session_counts_for_each() {
    let two = Two::with_session("all", gits()[0].clone());
    let mut machine = two.machine(&two.a);
    machine.refuses = Some(" gc ");
    purge_on(&mut machine, SESSION, 2);
    let mut machine = two.machine(&two.a);
    machine.refuses = Some(" gc ");
    purge_on(&mut machine, "codex:7", 2);
    noted_facts(&two.a);
    let mut machine = two.machine(&two.a);
    machine.keeps = Some("state/facts/");
    let ran = run_on(&["fetch", "--json"], &mut machine);
    assert_eq!((ran.status, number(&ran.json(), "purgingHere")), (2, 2));
    assert_eq!(two.run(&two.a, &["fetch"]).status, 0);
    assert_eq!(two.a.names("state/purging"), [""; 0]);
}
