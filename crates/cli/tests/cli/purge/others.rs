//! What only a ref of somebody else holds in the store of a clone (ARCHITECTURE section 5.6).

use super::left::is_removed;
use super::*;

/// Where a person keeps something. Git lets a branch name commits only.
const KEPT: &str = "refs/kept/x";

/// Runs Git in the store as a person does, and gives its answer.
pub(super) fn by_hand(one: &Fixture, arguments: &[&str]) -> String {
    let name = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    git(one.store(), &[&name[..], arguments].concat())
        .trim()
        .to_string()
}

/// The commit of the session before its last capture, which no ref of gitregister leads to any more.
pub(super) fn earlier(two: &Two, one: &Fixture) -> String {
    let name = crate::sync::session_name(SESSION);
    let before = by_hand(one, &["rev-parse", &name]);
    one.did(SESSION, &format!("{MARKER} once more"), 3, "HEAD");
    two.sync(one, &[], 0);
    assert!(!one.led_to().contains(&before));
    before
}

fn with_the_same_tree(_: &Two, one: &Fixture) -> String {
    let tree = format!("{}^{{tree}}", crate::sync::session_name(SESSION));
    by_hand(one, &["commit-tree", "-m", "mine", &tree])
}

fn the_tree(_: &Two, one: &Fixture) -> String {
    let tree = format!("{}^{{tree}}", crate::sync::session_name(SESSION));
    by_hand(one, &["rev-parse", &tree])
}

fn a_transcript(_: &Two, one: &Fixture) -> String {
    let name = crate::sync::session_name(SESSION);
    let paths = by_hand(one, &["ls-tree", "-r", "--name-only", &name]);
    let path = paths.lines().find(|path| path.ends_with("/transcript"));
    by_hand(one, &["rev-parse", &format!("{name}:{}", path.unwrap())])
}

type Place = fn(&Two, &Fixture) -> String;

const PLACES: [(&str, Place); 4] = [
    ("an earlier commit", earlier),
    ("a commit with its tree", with_the_same_tree),
    ("its tree", the_tree),
    ("a transcript", a_transcript),
];

/// Checks what every output says of a session whose commits are gone, while a ref of somebody else may keep its content.
#[track_caller]
fn says_may_be(ran: &Ran, what: &str) {
    assert_eq!(ran.status, 2, "{what} {ran:?}");
    let all = format!("{}{}", ran.out, ran.err);
    assert!(
        !all.contains("still in") && !all.contains("removed from this clone"),
        "{what} {all}"
    );
    assert!(!all.contains(MARKER));
}

// REQ-PRIV-002: every commit of the session is gone, and a ref of somebody else still leads to its content. No command calls it
// done, `purge` names the ref and says how it goes, and when the person has deleted it, whichever command is next finishes.
#[test]
fn what_only_a_ref_of_somebody_else_leads_to_is_said() {
    let commands: [&[&str]; 3] = [&["purge", SESSION], &["sync"], &["fetch"]];
    for git_program in gits() {
        for (number_of_place, (what, place)) in PLACES.into_iter().enumerate() {
            let two = Two::with_session("all", git_program.clone());
            let one = &two.a;
            let kept = place(&two, one);
            by_hand(one, &["update-ref", KEPT, &kept]);
            for _ in 0..2 {
                let ran = two.run(one, &["purge", SESSION]);
                says_may_be(&ran, what);
                let words = format!(
                    "the store of this clone holds objects that are under no ref of gitregister, and they may be content of the session. Refs that gitregister neither reads nor deletes lead to some: {KEPT}. If nothing needs {KEPT}, delete it with: {git} update-ref --no-deref -d '{KEPT}' {kept}; everything that only it leads to goes with the next run then, also what is not of this session (to keep that, run first: {git} bundle create <file> '{KEPT}'). Then run the command again.",
                    git = format!("git --git-dir='{}'", one.layout().store())
                );
                assert!(ran.err.contains(&words), "{what} {}", ran.err);
                assert!(!is_removed(&two.purge(one, 2)));
                assert!(one.holds(MARKER), "{what}");
                assert_eq!((one.waits(SESSION), one.is_open_here()), (vec![], true));
            }
            for command in [&["sync"][..], &["fetch"], &["sync", "--dry-run"]] {
                let ran = two.run(one, command);
                says_may_be(&ran, what);
                let words = "it is not known that all of its content is gone from this clone: 'gitregister purge codex:1' says why.";
                assert!(ran.err.contains(words), "{}", ran.err);
            }
            assert_eq!(one.status_here(), 1);
            assert_eq!(by_hand(one, &["rev-parse", KEPT]), kept);

            by_hand(one, &["update-ref", "-d", KEPT]);
            let last = commands[number_of_place % commands.len()];
            assert_eq!(two.run(one, last).status, 0, "{what} {last:?}");
            one.is_rid();
        }
    }
}

// REQ-PRIV-002: a ref of somebody else on what gitregister keeps anyway holds nothing of its own, also when only an old commit
// of the ledger has it.
#[test]
fn a_ref_on_what_gitregister_keeps_changes_nothing() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let other = crate::sync::session_name("codex:7");
        let first = by_hand(
            one,
            &["rev-list", "--max-parents=0", "refs/register/ledger"],
        );
        let first = first.lines().next().unwrap().to_string();
        for (number, name) in [
            other.clone(),
            format!("{other}^{{tree}}"),
            "refs/register/ledger".into(),
            first.clone(),
            format!("{first}^{{tree}}"),
            "refs/register/ledger~1^{tree}".into(),
        ]
        .iter()
        .enumerate()
        {
            let id = by_hand(one, &["rev-parse", name]);
            by_hand(one, &["update-ref", &format!("refs/kept/{number}"), &id]);
        }
        assert!(is_removed(&two.purge(one, 0)));
        assert_eq!(two.run(one, &["sync"]).status, 0);
        one.is_rid();
        assert_eq!(
            by_hand(one, &["for-each-ref", "refs/kept"]).lines().count(),
            6
        );
    }
}

// REQ-PRIV-002: the same in a clone that receives the tombstone. It does not count the session as removed.
#[test]
fn a_receiving_clone_asks_too() {
    for git_program in gits() {
        for (what, place) in PLACES {
            let two = Two::with_session("all", git_program.clone());
            let one = &two.b;
            two.sync(one, &[], 0);
            let kept = place(&two, one);
            by_hand(one, &["update-ref", KEPT, &kept]);
            two.sync(&two.a, &[], 0);
            two.purge(&two.a, 0);
            let ran = two.run(one, &["fetch", "--json"]);
            says_may_be(&ran, what);
            let origin = list(&ran.json(), "remotes").remove(0);
            assert!(origin.get("error").is_none());
            assert_eq!(number(origin.get("arrived").unwrap(), "removedHere"), 0);
            assert_eq!(number(&ran.json(), "purgingHere"), 1);
            assert_eq!((one.waits(SESSION), one.is_open_here()), (vec![], true));
            says_may_be(&two.run(one, &["fetch"]), what);
            let ran = two.run(one, &["purge", SESSION]);
            assert!(ran.status == 2 && ran.err.contains(KEPT), "{what} {ran:?}");
            by_hand(one, &["update-ref", "-d", KEPT]);
            assert_eq!(two.run(one, &["fetch"]).status, 0);
            one.is_rid();
        }
    }
}

// REQ-PRIV-002: refs below the place of the register that this version neither reads nor deletes are somebody else's too: one of
// a remote whose name gitregister refuses, and one of a kind that it does not know.
#[test]
fn a_ref_of_the_register_that_is_not_known_counts_too() {
    let id = key(SESSION).id().as_str().to_string();
    for name in [
        format!("refs/register/remotes/-odd/sessions/{}/{id}", &id[..2]),
        format!("refs/register/other/{id}"),
        "refs/register/tmp/odd".to_string(),
    ] {
        let two = Two::with_session("all", gits()[0].clone());
        let one = &two.a;
        let kept = earlier(&two, one);
        by_hand(one, &["update-ref", &name, &kept]);
        let ran = two.run(one, &["purge", SESSION]);
        says_may_be(&ran, &name);
        assert!(ran.err.contains(&name) && one.holds(MARKER), "{ran:?}");
        by_hand(one, &["update-ref", "-d", &name]);
        assert_eq!(two.run(one, &["fetch"]).status, 0);
        one.is_rid();
    }
}

// REQ-PRIV-002: Git cannot say what the ref holds. That is a failure, so nothing is called done.
#[test]
fn a_look_that_fails_is_no_answer() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    let kept = with_the_same_tree(&two, one);
    by_hand(one, &["update-ref", KEPT, &kept]);
    let mut machine = two.machine(one);
    machine.refuses = Some("rev-list --objects");
    let done = purge_on(&mut machine, SESSION, 2);
    assert!(!is_removed(&done) && !text(&done, "error").contains(KEPT));
    assert!(one.is_open_here());
    assert!(text(&two.purge(one, 2), "error").contains(KEPT));
}

// REQ-PRIV-002, REQ-NFR-004: the store is asked after each removal, once.
#[test]
fn the_store_is_asked_once() {
    let two = Two::with_session("all", gits()[0].clone());
    let mut machine = two.machine(&two.a);
    purge_on(&mut machine, SESSION, 0);
    let git = machine.git.iter();
    let asked = git.filter(|git| git.contains("--batch-all-objects"));
    assert_eq!(asked.count(), 1, "{:?}", machine.git);
}
