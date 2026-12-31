//! Remotes to which nothing goes for a reason of their own, and what is said about them.

use super::*;
use crate::make::link;

// REQ-SYNC-001: with two push URLs nobody would see when one of the repositories stays behind.
#[test]
fn a_remote_with_two_push_urls_gets_nothing() {
    let two = Two::sharing("all", gits()[0].clone());
    two.plant(None, &[link(1, 1, 0)]);
    two.a.did("codex:1", "one", 1, "HEAD");
    let other = two.a.dir.at("other.git");
    for url in [&two.remote, &other] {
        git(
            &two.a.code,
            &["remote", "set-url", "--add", "--push", "origin", url],
        );
    }
    let one = two.sync(&two.a, &[], 2);
    assert_eq!(ends(&one), as_ends("merged", "unfit"));
    assert!(text(&one, "error").contains("`remote.origin.pushurl`"));
    assert_eq!((two.records_on_remote().len(), two.a.error()), (1, None));
    let push = list(one.get("urls").unwrap(), "push");
    assert_eq!(
        push,
        [Json::String(two.remote.clone()), Json::String(other)]
    );
}

// REQ-SYNC-005: a branch of that name takes the push of the ledger for itself, and is named.
#[test]
fn a_branch_that_is_called_like_the_ledger_is_named() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        let branch = format!("refs/heads/{LEDGER_REF}");
        let main = two.a.id("HEAD");
        git(&two.remote, &["update-ref", &branch, &main]);
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(text(&one, "published"), "refused");
        let problem = text(&one, "error");
        assert!(problem.contains(&format!("'{branch}'")), "{problem}");
        assert_eq!(refs(&two.remote, &branch), [(branch.clone(), main)]);
        assert!(two.refs().is_empty());
        assert_eq!(two.a.error(), Some("refused"));
    }
}

// REQ-SYNC-003: one remote that fails does not stop the others, and a remote that only `share` names is one of them.
#[test]
fn one_remote_that_fails_does_not_stop_the_others() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let gone = two.a.dir.at("gone.git");
    git(&two.a.code, &["remote", "add", "alpha", &gone]);
    git(&two.a.code, &["config", "register.alpha.fetch", "true"]);
    git(&two.a.code, &["config", "register.origin.fetch", "false"]);
    let ran = two.run(&two.a, &["sync", "--json"]);
    assert_eq!(ran.status, 2);
    let names: Vec<String> = list(&ran.json(), "remotes")
        .iter()
        .map(|one| text(one, "remote"))
        .collect();
    assert_eq!(names, ["alpha", "origin"]);
    let alpha = &list(&ran.json(), "remotes")[0];
    assert_eq!(ends(alpha), as_ends("unreachable", "not tried"));
    assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
    assert_eq!(two.refs().len(), 2);
}

// REQ-SYNC-001, REQ-PRIV-001: `register.<remote>.commits` names the remote that says what is published.
#[test]
fn another_remote_can_say_what_is_published() {
    let two = Two::new(gits()[0].clone());
    let records = two.a.dir.at("records.git");
    git("/", &["init", "-q", "--bare", &records]);
    git(&two.a.code, &["remote", "add", "records", &records]);
    two.a.did("codex:1", "one", 1, "HEAD");
    two.a.ok(&["share", "records", "ledger"]);
    let ran = two.run(&two.a, &["sync", "records", "--json"]);
    let one = about(&ran, "records");
    assert_eq!(held(&one), ["record unpublished", "session unpublished"]);
    two.a
        .ok(&["share", "records", "ledger", "--commits", "origin"]);
    let ran = two.run(&two.a, &["sync", "records", "--json"]);
    assert_eq!(sent(&about(&ran, "records")), [1, 1, 0, 0]);
    assert!(two.refs().is_empty() && refs(&records, "refs/").len() == 1);
    // When that one does not answer, nothing is known and nothing goes.
    two.a.did("codex:2", "two", 1, "HEAD");
    fs::rename(&two.remote, format!("{}.away", two.remote)).unwrap();
    let ran = two.run(&two.a, &["sync", "records", "--json"]);
    assert_eq!(ran.status, 2);
    let one = about(&ran, "records");
    assert_eq!(text(&one, "published"), "unreachable");
    assert!(text(&one, "error").contains("'origin'"));
}

// REQ-SYNC-001: heads that this clone does not have can hide that a commit is published, and that is said.
#[test]
fn heads_that_are_not_here_are_counted() {
    let two = Two::sharing("ledger", gits()[0].clone());
    // The other clone merges the commit of this one under a branch that this one never fetched.
    let local = two.a.committed("local");
    two.a.did("codex:1", "one", 1, "HEAD");
    git(&two.b.code, &["fetch", "-q", &two.a.code, "main"]);
    git(&two.b.code, &["reset", "-q", "--hard", &local]);
    two.b.committed("on top");
    git(
        &two.b.code,
        &["push", "-q", "origin", "HEAD:refs/heads/theirs"],
    );
    let one = two.sync(&two.a, &[], 0);
    assert_eq!((number(&one, "headsNotHere"), sent(&one)), (1, [0; 4]));
    let ran = two.run(&two.a, &["sync"]);
    assert!(
        ran.out.contains("run 'git fetch origin' first"),
        "{}",
        ran.out
    );
    git(&two.a.code, &["fetch", "-q", "origin"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(
        (number(&one, "headsNotHere"), sent(&one)),
        (0, [1, 1, 0, 0])
    );
}

// REQ-SYNC-001, REQ-SYNC-005: a signed push that cannot be signed is a push that failed. Nobody was asked for anything, so nothing
// is remembered, and Git's words say what it was.
#[test]
fn a_push_that_cannot_be_signed_goes_nowhere() {
    for git_program in gits() {
        let two = Two::sharing("ledger", git_program);
        two.a.did("codex:1", "one", 1, "HEAD");
        git(&two.remote, &["config", "receive.certNonceSeed", "x"]);
        let signer = two.a.dir.at("signer");
        two.a.script(&signer, "echo 'no key here' >&2; exit 1");
        for (name, value) in [
            ("push.gpgSign", "true"),
            ("gpg.program", &signer),
            ("user.signingKey", "x"),
        ] {
            git(&two.a.code, &["config", name, value]);
        }
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(ends(&one), as_ends("no ledger", "unreachable"));
        assert_eq!((two.a.error(), two.refs()), (None, vec![]));
        let ran = two.run(&two.a, &["sync", "origin"]);
        assert!(ran.out.contains("  Git: error: gpg failed"), "{}", ran.out);
        assert!(ran.err.contains("Git did not start the push"), "{ran:?}");
        assert!(!ran.err.contains("remote gave no answer"), "{ran:?}");
    }
}

// REQ-PRIV-001, REQ-NFR-008: of a URL with a query nothing but the start is shown or noted, and what Git and the remote say
// is held back, because it can repeat the URL.
#[test]
fn a_secret_in_a_url_is_said_nowhere() {
    const SECRET: &str = "hunter2hunter2";
    let two = Two::new(gits()[0].clone());
    let place = format!("{}?token={SECRET}", two.remote);
    fs::rename(&two.remote, &place).unwrap();
    let url = format!("file://{place}");
    git(&two.a.code, &["remote", "set-url", "origin", &url]);
    two.a.ok(&["share", "origin", "all"]);
    two.a.did("codex:1", "one", 1, "HEAD");
    let hook = format!("echo 'refused at {url}' >&2; exit 1");
    two.a.script(&format!("{place}/hooks/pre-receive"), &hook);
    let mut said = String::new();
    for arguments in [&["sync", "--dry-run"][..], &["sync"], &["sync", "--json"]] {
        let ran = two.run(&two.a, arguments);
        assert_eq!(
            ran.status,
            if arguments.len() == 2 && arguments[1] == "--dry-run" {
                0
            } else {
                2
            }
        );
        said += &(ran.out + &ran.err);
    }
    let error = fs::read_to_string(two.a.error_path()).unwrap();
    assert!(error.contains(&format!("file://{}", two.remote)), "{error}");
    said += &error;
    assert!(
        said.contains("refused") && !said.contains("refused at"),
        "{said}"
    );
    assert!(!said.contains(SECRET) && !said.contains("token"), "{said}");
}

// REQ-STORE-006: while somebody else has the store nothing is sent, and it is said that it is that.
#[test]
fn a_store_that_is_locked_sends_nothing() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    let mut machine = two.machine(&two.a);
    machine.busy = usize::MAX;
    let one = two.sync_on(&mut machine, &[], 2);
    assert_eq!(text(&one, "published"), "not tried");
    assert!(text(&one, "error").contains("another gitregister command is running"));
    assert!(two.refs().is_empty() && two.a.error().is_none());
}

// REQ-SYNC-006: a `fetch` that went well says nothing about a push, so what is remembered of one stays until a `sync` went well. A
// problem of a fetch is over, and so is a note that nobody can read. One of a newer version belongs to that version.
#[test]
fn a_fetch_removes_only_what_a_fetch_can_say() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", "one", 1, "HEAD");
    two.hook("pre-receive", "exit 1");
    two.sync(&two.a, &[], 2);
    let refused = fs::read(two.a.error_path()).unwrap();
    let refused = String::from_utf8(refused).unwrap();
    assert!(refused.contains("\"kind\":\"refused\""), "{refused}");
    let of_kind = |kind: &str| refused.replacen("\"refused\"", &format!("\"{kind}\""), 1);
    let newer = refused.replacen("\"v\":1", "\"v\":2", 1);
    assert_ne!(newer, refused);
    let cases = [
        (refused.clone(), true),
        (of_kind("unsigned"), true),
        (newer, true),
        (of_kind("missing"), false),
        (of_kind("replaced"), false),
        (of_kind("invalid"), false),
        (of_kind("incomplete"), false),
        ("x".to_string(), false),
    ];
    for (note, stays) in cases {
        fs::write(two.a.error_path(), &note).unwrap();
        assert_eq!(two.run(&two.a, &["fetch", "origin"]).status, 0);
        let left = fs::read_to_string(two.a.error_path()).ok();
        assert_eq!(left, stays.then(|| note.clone()), "{note}");
    }
    fs::write(two.a.error_path(), &refused).unwrap();
    fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
    two.sync(&two.a, &[], 0);
    assert_eq!(two.a.error(), None);
}

// REQ-SYNC-005, REQ-PRIV-002. A removal after the completeness check but before Git
// pushes can take the unreferenced draft. This is not evidence that the remote is down.
#[test]
fn a_missing_draft_is_reported_as_a_change_of_the_store() {
    for program in gits() {
        let two = Two::sharing("ledger", program);
        two.a.did("codex:1", "one", 1, "HEAD");
        two.a.did("codex:2", "two", 1, "HEAD");
        two.a.ok(&["private", "codex:2"]);
        let store = two.a.store();
        let mut machine = two.machine(&two.a);
        machine.before_git = Some(Box::new(move |args| {
            if args.contains(&"push") {
                git(&store, &["gc", "-q", "--prune=now"]);
            }
        }));
        let one = two.sync_on(&mut machine, &[], 2);
        let why = text(&one, "error");
        assert!(
            why.contains("store changed") && why.contains("sync origin"),
            "{one:?}"
        );
        assert!(!why.contains("no answer"), "{one:?}");
        assert_eq!(text(&one, "published"), "not tried");
        assert_eq!(two.a.error(), None);
        assert!(two.refs().is_empty());
        two.sync(&two.a, &[], 0);
        two.remote_is_whole();
    }
}
