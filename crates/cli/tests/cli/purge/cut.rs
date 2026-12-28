//! A purged session whose refs are still here while no file says so (ARCHITECTURE section 5.6): the next command finds it by the
//! refs.

use register_kernel::names::remote_session_ref;

use super::*;
use crate::recorded::tombstone;

const LEDGER: &str = "refs/register/ledger";
const KEPT_LEDGER: &str = "refs/register/remotes/origin/ledger";

/// Brings a clone to where nothing but its tombstone is written, and no file. The order of a purge does not leave that.
#[track_caller]
fn cuts_short(one: &Fixture) {
    one.add(vec![tombstone(SESSION, None)]);
    is_cut_short(one);
}

#[track_caller]
fn is_cut_short(one: &Fixture) {
    one.shows_purged();
    assert!(one.refs().contains(&crate::sync::session_name(SESSION)));
    assert!(one.holds(MARKER) && !fs::exists(one.note(SESSION)).unwrap());
}

// REQ-PRIV-002, REQ-STORE-007: `sync` alone finishes it here and on the remote, also when only the deletion makes it go there,
// and so does `purge`. `fetch` finishes it here and leaves the remote to them.
#[test]
fn a_purge_that_was_cut_short_is_finished_by_any_command() {
    for git_program in gits() {
        for command in [
            &["sync"][..],
            &["sync", "origin"],
            &["purge", SESSION],
            &["fetch"],
        ] {
            let two = Two::with_session("all", git_program.clone());
            let one = &two.a;
            cuts_short(one);
            assert!(two.has_marker());
            if command == ["sync"] {
                // Nothing is enabled for the remote, so only the note leads there.
                one.ok(&["share", "origin", "none"]);
                git(&one.code, &["config", "register.origin.fetch", "false"]);
            }
            let mut ran = two.run(one, command);
            if command == ["sync"] {
                // Nobody knows who ordered it, so without a consent it is left to a person.
                let words = "'gitregister purge codex:1' deletes it there too";
                assert!(ran.status == 2 && ran.err.contains(words), "{ran:?}");
                assert!(two.has_marker());
                ran = two.run(one, &["purge", SESSION]);
            }
            assert_eq!(ran.status, 0, "{command:?} {}", ran.err);
            assert!(!one.holds(MARKER) && one.holds("Done."));
            assert_eq!(one.status_here(), 0);
            if command == ["fetch"] {
                assert_eq!(one.waits(SESSION), [("origin".to_string(), None)]);
                assert!(two.has_marker() && !one.is_open_here());
                let ran = two.run(one, &["sync"]);
                assert_eq!(ran.status, 0, "{}", ran.err);
            }
            assert!(
                !two.has_marker() && two.tombstones().len() == 1,
                "{command:?}"
            );
            one.is_rid();
        }
    }
}

// REQ-PRIV-002: what the file says before the first ref goes: that the removal is not finished, and the remote.
#[test]
fn the_note_comes_before_the_first_ref_goes() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    cuts_short(one);
    let mut machine = two.machine(one);
    machine.refuses = Some(" gc ");
    let ran = run_on(&["fetch"], &mut machine);
    assert_eq!(ran.status, 2);
    assert_eq!(
        (one.waits(SESSION), one.is_open_here()),
        (vec![("origin".into(), None)], true)
    );
    // Without a note the refs stay, for the next run to find.
    let two = Two::with_session("all", gits()[0].clone());
    cuts_short(&two.a);
    let mut machine = two.machine(&two.a);
    machine.unwritten = Some("state/purging/");
    assert_eq!(run_on(&["fetch"], &mut machine).status, 2);
    // The merge drops its own ref and the one that is kept, and it must not do that without a note either.
    is_cut_short(&two.a);
    assert_eq!(two.run(&two.a, &["sync"]).status, 0);
    two.a.is_rid();
}

/// Brings a clone to where a `fetch` was that ended after its merge, before anything of the session was noted or removed.
fn has_merged_only(two: &Two, one: &Fixture) {
    let (register, saved) = (one.register(), one.dir.at("before"));
    crate::copy(&register, &saved);
    assert_eq!(two.run(one, &["fetch"]).status, 0);
    let merged = one.dir.at("merged");
    crate::copy(&one.store(), &merged);
    crate::copy(&saved, &register);
    let refs = [LEDGER, KEPT_LEDGER].map(|name| format!("+{name}:{name}"));
    git(one.store(), &["fetch", "-q", &merged, &refs[0], &refs[1]]);
    is_cut_short(one);
}

// REQ-PRIV-002, REQ-STORE-007: a tombstone that arrived. The file names the remote, which is looked at, has nothing, and leaves it.
#[test]
fn a_fetch_that_was_cut_short_is_finished() {
    for git_program in gits() {
        for command in ["fetch", "sync"] {
            let two = Two::with_session("all", git_program.clone());
            two.purge(&two.a, 0);
            let one = &two.b;
            has_merged_only(&two, one);
            let mut machine = two.machine(one);
            machine.refuses = Some(" gc ");
            assert_eq!(run_on(&[command], &mut machine).status, 2);
            assert_eq!((one.waits(SESSION), one.is_open_here()), (vec![], true));
            let ran = two.run(one, &[command]);
            assert_eq!(ran.status, 0, "{}", ran.err);
            one.is_rid();

            let two = Two::with_session("all", git_program.clone());
            two.purge(&two.a, 0);
            has_merged_only(&two, &two.b);
            assert_eq!(two.run(&two.b, &[command]).status, 0);
            two.b.is_rid();
        }
    }
}

// REQ-PRIV-002: each kind of ref alone is enough: the own one, one that is kept of a remote, and one of a killed writer. The
// remote cannot be reached.
#[test]
fn each_kind_of_ref_is_found() {
    let id = key(SESSION).id().as_str().to_string();
    let own = crate::sync::session_name(SESSION);
    let kept = remote_session_ref("origin", &id).unwrap();
    let draft = format!("refs/register/tmp/1766430000000000000-2-3/{id}");
    for stays in [&own, &kept, &draft] {
        let two = Two::with_session("all", gits()[0].clone());
        let one = &two.a;
        git(one.store(), &["update-ref", &draft, &own]);
        let commit = by_hand(one, &["rev-parse", &own]);
        one.add(vec![tombstone(SESSION, None)]);
        for name in [&own, &kept, &draft] {
            git(one.store(), &["update-ref", "-d", name]);
        }
        git(one.store(), &["update-ref", stays, &commit]);
        let mut machine = two.machine(one);
        machine.refuses = Some("ls-remote");
        let ran = run_on(&["fetch"], &mut machine);
        assert_eq!(ran.status, 2);
        assert!(
            !one.holds(MARKER) && !one.led_to().contains(&commit),
            "{stays}"
        );
        assert_eq!(
            one.waits(SESSION),
            [("origin".to_string(), None)],
            "{stays}"
        );
    }
}

// REQ-PRIV-002: nothing is enabled, so no remote is asked, and it is finished here all the same.
#[test]
fn it_is_finished_without_a_remote_too() {
    for command in ["sync", "fetch"] {
        let one = Fixture::with_store("sha256");
        one.did(SESSION, MARKER, 1, "HEAD");
        one.did("codex:7", "stays", 1, "HEAD");
        one.add(vec![tombstone(SESSION, None)]);
        is_cut_short(&one);
        assert_eq!(one.run(&[command]).status, 0);
        one.is_rid();
    }
}

// REQ-PRIV-002, REQ-STORE-003: another command finishes it while this one waits for the lock. Nothing is noted anew.
#[test]
fn what_another_command_finished_meanwhile_is_not_begun_again() {
    let two = Two::with_session("all", gits()[0].clone());
    cuts_short(&two.a);
    let mut machine = two.machine(&two.a);
    let code = two.a.code.clone();
    let mut is_first = true;
    machine.before_lock = Some(Box::new(move || {
        if std::mem::take(&mut is_first) {
            assert_eq!(
                run_on(&["purge", SESSION], &mut Disturbed::new(&code)).status,
                0
            );
        }
    }));
    let ran = run_on(&["fetch"], &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.err);
    two.a.is_rid();
}

// REQ-INST-004: the register goes while the command waits for the lock to finish the purge. No remote is asked, and nothing of
// the register is made again.
#[test]
fn a_register_that_goes_meanwhile_stays_gone() {
    for command in ["sync", "fetch"] {
        let two = Two::with_session("all", gits()[0].clone());
        cuts_short(&two.a);
        let mut machine = two.machine(&two.a);
        machine.busy = 1;
        let code = two.a.code.clone();
        machine.instead_of_pause = Some(Box::new(move || {
            crate::real(&code).remove_register().unwrap();
        }));
        let ran = run_on(&[command], &mut machine);
        assert!(ran.status == 2 && ran.out.is_empty(), "{ran:?}");
        let asked = machine.git.iter().any(|git| git.contains("ls-remote"));
        assert!(!asked, "{:?}", machine.git);
        assert!(!fs::exists(two.a.register()).unwrap());
    }
}

// REQ-PRIV-002: the same, and the user gave the remote up meanwhile. It does not wait again.
#[test]
fn a_remote_that_was_given_up_meanwhile_does_not_wait_again() {
    let two = Two::with_session("all", gits()[0].clone());
    cuts_short(&two.a);
    let mut machine = two.machine(&two.a);
    let (code, remote, away) = (
        two.a.code.clone(),
        two.remote.clone(),
        two.a.dir.at("away.git"),
    );
    let mut is_first = true;
    machine.before_lock = Some(Box::new(move || {
        if std::mem::take(&mut is_first) {
            fs::rename(&remote, &away).unwrap();
            let purge = ["purge", SESSION, "--give-up", "origin"];
            assert_eq!(run_on(&purge[..2], &mut Disturbed::new(&code)).status, 2);
            assert_eq!(run_on(&purge, &mut Disturbed::new(&code)).status, 0);
            fs::rename(&away, &remote).unwrap();
        }
    }));
    let ran = run_on(&["fetch"], &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.err);
    two.a.is_rid();
}

// REQ-PRIV-002, REQ-NFR-007: a damaged file is written anew, and the command says so. Beside one of a newer version nothing goes.
#[test]
fn a_file_that_cannot_be_read_is_replaced_or_stays() {
    let two = Two::with_session("all", gits()[0].clone());
    cuts_short(&two.a);
    let note = two.a.note(SESSION);
    crate::write(&note, b"{");
    let ran = two.run(&two.a, &["fetch"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.err.contains("so it was written anew"), "{}", ran.err);
    assert!(!two.a.holds(MARKER));
    assert_eq!(two.a.waits(SESSION), [("origin".to_string(), None)]);

    let two = Two::with_session("all", gits()[0].clone());
    cuts_short(&two.a);
    let (note, newer) = (two.a.note(SESSION), br#"{"t":"purging","v":9}"#);
    crate::write(&note, newer);
    let ran = two.run(&two.a, &["fetch"]);
    assert!(
        ran.status == 2 && ran.err.contains("newer gitregister"),
        "{}",
        ran.err
    );
    assert!(two.a.holds(MARKER));
    assert_eq!(fs::read(&note).unwrap(), newer);
}

// REQ-PRIV-002: the ledger cannot be read at all, so nobody knows whether a purge was cut short. With no remote to say what is
// wrong with it, the command says it itself.
#[test]
fn a_ledger_that_says_nothing_is_no_good_news() {
    for command in ["sync", "fetch"] {
        let one = Fixture::with_store("sha1");
        one.did("codex:7", "stays", 1, "HEAD");
        assert_eq!(one.run(&[command]).status, 0);
        let other = crate::sync::session_name("codex:7");
        by_hand(&one, &["update-ref", LEDGER, &other]);
        let ran = one.run(&[command]);
        assert!(ran.status == 2 && ran.err.contains("ledger"), "{ran:?}");
    }
}

// REQ-PRIV-002: a record elsewhere in the ledger is damaged, so nothing can be merged. The purge is finished here all the same,
// and the command says what is wrong with the ledger.
#[test]
fn a_damaged_ledger_does_not_keep_the_content() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    one.add(vec![tombstone(SESSION, None)]);
    let blob = by_hand(one, &["hash-object", "-w", "/dev/null"]);
    let entry = format!("100644,{blob},links/zz/x");
    let index = format!("GIT_INDEX_FILE={}", one.dir.at("index"));
    let script = format!(
        "export {index}; cd '{}' && git read-tree {LEDGER} && git update-index --add --cacheinfo {entry} && tree=$(git write-tree) && git update-ref {LEDGER} $(git -c user.name=t -c user.email=t@example.com commit-tree -m x -p {LEDGER} $tree)",
        one.store()
    );
    let done = Command::new("sh")
        .args(["-c", &script])
        .envs([crate::support::ceiling()])
        .status();
    assert!(done.unwrap().success());
    let ran = two.run(one, &["fetch"]);
    assert_eq!(ran.status, 2, "{}", ran.err);
    assert!(!one.holds(MARKER));
}

// REQ-NFR-004: looking for such a purge costs an ordinary run no call of Git: what it reads is what the remote needs next. Nobody
// waits for the lock once more either.
#[test]
fn an_ordinary_run_reads_everything_once() {
    let two = Two::with_session("all", gits()[0].clone());
    // The ledger here is another one than that of the remote.
    two.a.did("codex:8", "more", 1, "HEAD");
    let tree = by_hand(&two.a, &["rev-parse", &format!("{LEDGER}^{{tree}}")]);
    let mut machine = two.machine(&two.a);
    assert_eq!(run_on(&["fetch"], &mut machine).status, 0);
    let count = |words: &[&str]| {
        let git = machine.git.iter();
        git.filter(|git| words.iter().all(|word| git.contains(word)))
            .count()
    };
    assert_eq!(count(&["ls-tree", &tree]), 1, "{:?}", machine.git);
    // One with everything at the start, and one for this ref with the lock.
    assert_eq!(count(&["for-each-ref", KEPT_LEDGER]), 1);
    assert_eq!(machine.locked, 1);
}

fn by_hand(one: &Fixture, arguments: &[&str]) -> String {
    git(one.store(), arguments).trim().to_string()
}
