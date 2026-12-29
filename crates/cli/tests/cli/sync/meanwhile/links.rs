//! What a clone says about its own links and work, and what it does not ask for (the model `verification/models/sharing`).

use super::super::*;
use register_core::ids::CommitId;

/// Whether the ledger of a clone has the pair and says that it is withdrawn.
#[track_caller]
fn is_withdrawn(of: &Fixture, commit: &str, session: &str) -> bool {
    let commit = CommitId::new(commit).unwrap();
    let pair = of.ledger().pair(&commit, &key(session));
    assert!(!pair.links().is_empty() || pair.voids() > 0);
    pair.withdrawn()
}

// REQ-LINK-009, REQ-PRIV-004, REQ-SYNC-001: whoever saw the link sees that it was withdrawn, also when its commit is on no branch of the
// remote any more, and when the session is private by now. Of a private session nothing else goes.
// model: Sharing.AWithdrawalReachesTheOthers, Sharing.NothingPrivateIsSent
#[test]
fn a_withdrawal_goes_where_its_link_is() {
    for git_program in gits() {
        for is_private in [false, true] {
            let two = Two::sharing("all", git_program.clone());
            git(&two.a.code, &["checkout", "-q", "-b", "topic"]);
            let commit = two.a.committed("topic");
            git(&two.a.code, &["push", "-q", "origin", "topic"]);
            two.a.did("codex:1", "one", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            two.sync(&two.b, &[], 0);
            assert!(!is_withdrawn(&two.b, &commit, "codex:1"));
            let before = (two.records_on_remote(), two.session_on_remote("codex:1"));
            if is_private {
                // More of the session that must stay here.
                two.a.did("codex:1", "one", 2, "main");
                two.a.ok(&["private", "codex:1"]);
            } else {
                git(&two.a.code, &["push", "-q", "origin", ":topic"]);
            }
            two.a.ok(&["unlink", &commit, "codex:1"]);
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(sent(&one), [0, 0, 1, 0], "{is_private}: {one:?}");
            let mut records = two.records_on_remote();
            records.retain(|path| !before.0.contains(path));
            assert_eq!(records.len(), 1, "{records:?}");
            assert!(records[0].starts_with("voids/"), "{records:?}");
            assert_eq!(two.session_on_remote("codex:1"), before.1);
            two.sync(&two.b, &[], 0);
            assert!(is_withdrawn(&two.b, &commit, "codex:1"), "{is_private}");
            // It is said once.
            assert_eq!(sent(&two.sync(&two.a, &[], 0)), [0; 4]);
        }
    }
}

// REQ-SYNC-002: a sync asks for no transcript that only others have. `transcript --fetch` gets one.
// model: Sharing.ATranscriptIsAskedFor
#[test]
fn a_sync_fetches_no_transcript_that_only_others_captured() {
    for git_program in gits() {
        for level in ["all", "ledger"] {
            let two = Two::sharing(level, git_program.clone());
            two.a.ok(&["share", "origin", "all"]);
            two.a.did("codex:1", "one", 1, "HEAD");
            two.a.did("codex:2", "two", 1, "HEAD");
            two.b.did("codex:2", "other", 2, "HEAD");
            two.sync(&two.a, &[], 0);
            for more in [&["--dry-run"][..], &[]] {
                let mut machine = two.machine(&two.b);
                two.sync_on(&mut machine, more, 0);
                let of_others = session_name("codex:1");
                let asks = |line: &&String| line.contains(" fetch ") && line.contains(&of_others);
                assert_eq!(machine.git.iter().find(asks), None, "{level}");
            }
            let there = |session: &str| two.session_on_remote(session).unwrap();
            assert!(has_object(&two.a, &there("codex:1")));
            assert!(!has_object(&two.b, &there("codex:1")), "{level}");
            // One that both captured gets the states of both.
            let states = 1 + usize::from(level == "all");
            assert_eq!(two.snapshots_on_remote("codex:2").len(), states);
            // The records about the other one are here.
            assert_eq!(
                two.b.ledger(),
                two.a.ledger().merge(&two.b.ledger()).unwrap()
            );
            assert!(two.b.ledger().session(&key("codex:1")).is_some());
        }
    }
}

// REQ-PRIV-002, REQ-SYNC-007: a transcript that the store keeps of the remote and that this clone never captured, as
// `transcript --fetch` leaves it, goes with the tombstone of somebody else.
#[test]
fn a_transcript_that_was_only_asked_for_goes_with_a_purge() {
    for command in ["fetch", "sync"] {
        let two = Two::sharing("all", gits()[0].clone());
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        two.sync(&two.b, &[], 0);
        two.b.knows_the_transcripts(&two.remote);
        let commit = two.session_on_remote("codex:1").unwrap();
        assert!(has_object(&two.b, &commit) && two.b.kept().len() == 2);
        assert_eq!(two.run(&two.a, &["purge", "codex:1"]).status, 0);
        assert_eq!(two.run(&two.b, &[command, "origin"]).status, 0);
        assert!(!has_object(&two.b, &commit) && two.b.kept().len() == 1);
    }
}

/// Whether a store has this object, with or without a ref that leads to it.
fn has_object(of: &Fixture, id: &str) -> bool {
    let all = [
        "cat-file",
        "--batch-all-objects",
        "--batch-check=%(objectname)",
    ];
    git(of.store(), &all).lines().any(|line| line == id)
}

/// A session with a commit that is only on the branch `x` of the remote `fork`, whose repository it gives too.
fn with_a_fork(git_program: std::path::PathBuf) -> (Two, String) {
    let two = Two::sharing("all", git_program);
    let fork = two.a.dir.at("fork.git");
    git("/", &["init", "-q", "--bare", &fork]);
    git(&two.a.code, &["remote", "add", "fork", &fork]);
    two.a.did("codex:1", "one", 1, "HEAD");
    git(&two.a.code, &["checkout", "-q", "-b", "x"]);
    two.a.committed("elsewhere");
    two.a.ok(&["link", "HEAD", "codex:1"]);
    git(&two.a.code, &["push", "-q", "fork", "x"]);
    git(&two.a.code, &["checkout", "-q", "main"]);
    git(&two.a.code, &["branch", "-q", "-D", "x"]);
    (two, fork)
}

// REQ-PRIV-005, REQ-SYNC-001: a commit of the session is only on a branch of another remote. The session waits, and the reason names
// that branch and what to do.
// model: Sharing.WorkElsewhereIsHeldBack
#[test]
fn work_that_only_a_fork_has_is_held_back() {
    for git_program in gits() {
        let (two, fork) = with_a_fork(git_program);
        let ran = two.run(&two.a, &["sync", "origin"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        for says in [
            "only 'fork/x' has commits",
            "'git fetch --prune fork'",
            "'gitregister allow <session>'",
        ] {
            assert!(ran.out.contains(says), "{says}: {}", ran.out);
        }
        let one = two.sync(&two.a, &[], 0);
        assert!(
            held(&one).contains(&"session pending work".to_string()),
            "{one:?}"
        );
        let sessions = list(&one, "held").into_iter();
        let mut sessions = sessions.filter(|held| text(held, "what") == "session");
        assert_eq!(text(&sessions.next().unwrap(), "branch"), "fork/x");
        // The first run sent the records about the published commit, and neither of them a transcript.
        assert_eq!((two.refs().len(), transcripts(&one).len()), (1, 0));

        // The way that the reason names.
        git(&fork, &["update-ref", "-d", "refs/heads/x"]);
        git(&two.a.code, &["fetch", "-q", "--prune", "fork"]);
        let one = two.sync(&two.a, &[], 0);
        assert_eq!(transcripts(&one), ["codex:1"], "{one:?}");
    }
}

// REQ-PRIV-005, REQ-SYNC-001, DECISIONS D101: no fetch drops a branch that no remote of this clone brings any more, so the reason has
// the command that does. Whoever pushed the branch chose its name.
#[test]
fn work_on_a_branch_that_no_remote_fetches_is_held_back() {
    for (name, command) in [
        ("x", "git branch -d -r 'fork/x'"),
        ("it's;$(id)", r"git branch -d -r 'fork/it'\''s;$(id)'"),
    ] {
        let (two, _) = with_a_fork(gits()[0].clone());
        let code = &two.a.code;
        let tip = git(code, &["rev-parse", "refs/remotes/fork/x"]);
        git(code, &["update-ref", "-d", "refs/remotes/fork/x"]);
        let full = format!("refs/remotes/fork/{name}");
        git(code, &["update-ref", &full, tip.trim()]);
        // The remote goes from the configuration alone, as after `git remote set-branches`.
        git(code, &["config", "--remove-section", "remote.fork"]);
        let ran = two.run(&two.a, &["sync", "origin"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!(!ran.out.contains("git fetch"), "{}", ran.out);
        let says = format!("only 'fork/{name}' has commits");
        assert!(ran.out.contains(&says), "{}", ran.out);
        assert!(
            ran.out.contains(&format!("{command} drops it")),
            "{}",
            ran.out
        );
        let done = std::process::Command::new("/bin/sh")
            .envs([crate::support::ceiling()])
            .args(["-c", command])
            .current_dir(code)
            .output();
        assert!(done.unwrap().status.success());
        assert_eq!(transcripts(&two.sync(&two.a, &[], 0)), ["codex:1"]);
    }
}

// REQ-SYNC-005, REQ-PRIV-005: the name of that branch is only shown. Where Git does not give it, the session is held back all the
// same, and the rest goes.
#[test]
fn a_branch_that_cannot_be_named_stops_nothing() {
    let (two, _) = with_a_fork(gits()[0].clone());
    let mut machine = two.machine(&two.a);
    machine.refuses = Some("--parents --stdin");
    let one = two.sync_on(&mut machine, &[], 0);
    assert_eq!(ends(&one), as_ends("no ledger", "done"));
    assert_eq!(two.a.error(), None);
    let mut held = list(&one, "held").into_iter();
    let session = held.find(|held| text(held, "what") == "session").unwrap();
    assert_eq!(
        (text(&session, "why"), session.get("branch")),
        ("pending work".to_string(), None)
    );
    let mut machine = two.machine(&two.a);
    machine.refuses = Some("--parents --stdin");
    let ran = run_on(&["sync", "origin"], &mut machine);
    let says = "only a branch of another remote has commits of the session";
    assert!(ran.out.contains(says), "{}", ran.out);
    // There is no name to say which command drops it.
    assert!(!ran.out.contains("git fetch"), "{}", ran.out);
}

// REQ-PRIV-002, REQ-STORE-007, D78. A merge bringing a tombstone is the
// opposite of a capture. The tombstone and the note must both be durable
// before a transaction can take away the ref of a fetched session.
// model: Store.NoLeftoverStays
#[test]
fn when_the_tombstone_has_just_arrived_the_ref_is_still_there() {
    use register_core::sync::purge::Purging;
    for program in gits() {
        let two = Two::sharing("all", program);
        let session = key("codex:1");
        two.a.did(session.as_str(), "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        two.sync(&two.b, &[], 0);
        two.b.knows_the_transcripts(&two.remote);
        let commit = two.session_on_remote(session.as_str()).unwrap();
        assert_eq!(two.run(&two.a, &["purge", session.as_str()]).status, 0);
        let note = format!(
            "{}/state/purging/{}",
            two.b.register(),
            session.id().as_str()
        );
        let fetch = ["fetch", "origin"];
        super::cut::killed_when(&two, &two.b, &fetch, || {
            two.b.ledger().session(&session).unwrap().purged()
        });
        assert_eq!(two.b.kept().len(), 2);
        let bytes = fs::read(&note).unwrap();
        let Parsed::Known(purging) = Purging::parse(&bytes).unwrap() else {
            panic!("newer note")
        };
        assert!(purging.is_open_here());
        let finished = two.run(&two.b, &fetch);
        assert_eq!(finished.status, 0, "{}{}", finished.out, finished.err);
        assert_eq!(two.b.kept().len(), 1);
        assert!(!has_object(&two.b, &commit));
        assert!(!fs::exists(note).unwrap());
    }
}
