//! Cases beside the specification tests of `reading_check`.

use e2e::reading::{
    ONE, TWO, agent_link, capture, has_item, naming, on_each_git, published, quiet, quiet_with,
    shaped, signing_key,
};
use e2e::{Format, Sandbox, Started, Transcript, text};

// REQ-FORGE-003, REQ-QUERY-006, REQ-STORE-004. No fetch, no register or code repository writes.
#[test]
fn check_takes_a_revision_in_bare_and_partial_clones() {
    on_each_git(|sandbox| {
        let source = quiet(sandbox, "source");
        let marked = source.commit_raw(&[("file", "change")], &naming("Named", &[ONE]));
        let bare = sandbox.clone_of(&source, "bare.git", &["--bare"]);
        let partial =
            sandbox.clone_of(&source, "partial", &["--filter=blob:none", "--no-checkout"]);
        for clone in [&bare, &partial] {
            clone.init_without_hooks();
            agent_link(clone, &marked, TWO);
            let args = ["check", "--policy", "linked", "HEAD", "--json"];
            let result = clone.ask(&args);
            let document = shaped("check", result.status(1));
            assert!(has_item(
                document.at("policies.0.failures"),
                "no link to the named session",
                &[("commit", &marked), ("session.key", ONE)]
            ));
            agent_link(clone, &marked, ONE);
            clone.ask(&args).ok();
        }
    });
}

// REQ-FORGE-003, REQ-LEDGER-006. The check looks again after a change of trust.
#[test]
fn signed_from_is_per_remote_and_check_ignores_the_memory() {
    on_each_git(|sandbox| {
        let repo = quiet_with(sandbox, "code", Format::Sha256);
        agent_link(&repo, &repo.head(), ONE);
        let (key, line) = signing_key(sandbox, "here");
        let signers = sandbox.file("signers", line);
        repo.git(&["config", "gpg.ssh.allowedSignersFile", &signers]);
        let first = published(&repo, None, None);
        let last = published(&repo, Some(&key), Some(&first));
        let publish = |remote: &str| {
            let name = format!("refs/register/remotes/{remote}/ledger");
            repo.store().git(&["update-ref", &name, &last]);
        };
        publish("one");
        let check = ["check", "--policy", "signed", "HEAD", "--json"];
        let setting = "register.one.signedFrom";
        repo.git(&["config", setting, &first]);
        repo.register(&["verify", "--require-signed"]).ok();
        assert_eq!(
            repo.ask(&check)
                .ok()
                .json()
                .at("policies.0.checked")
                .number(),
            1
        );
        std::fs::write(&signers, "").unwrap();
        let document = repo.ask(&check).status(1).json();
        assert!(has_item(
            document.at("policies.0.failures"),
            "not accepted",
            &[("ledgerCommit", &last)]
        ));
        repo.git(&["config", setting, &last]);
        assert_eq!(
            repo.ask(&check)
                .ok()
                .json()
                .at("policies.0.checked")
                .number(),
            0
        );
        publish("two");
        let document = repo.ask(&check).status(1).json();
        assert!(has_item(
            document.at("policies.0.failures"),
            "not signed",
            &[("remote", "two"), ("ledgerCommit", &first)]
        ));
        repo.git(&["config", setting, &repo.head()]);
        repo.ask(&check).status(2).says("signedFrom");
    });
}

// REQ-FORGE-003, REQ-SYNC-007. One unreachable remote does not hide another copy.
#[test]
fn transcripts_fetch_tries_the_next_remote() {
    on_each_git(|sandbox| {
        let source = quiet(sandbox, "code");
        let commit = source.commit_raw(&[], &naming("Story", &[ONE]));
        agent_link(&source, &commit, ONE);
        capture(sandbox, &source, ONE, "One start");
        let first = sandbox.bare("one.git", Format::Sha1);
        let last = sandbox.bare("two.git", Format::Sha1);
        for (name, remote) in [("a", &first), ("b", &last)] {
            source.git(&["remote", "add", name, text(&remote.dir)]);
            source.git(&["push", "-q", name, "main"]);
            source.register(&["share", name, "all"]).ok();
            source.register(&["sync", name]).ok();
        }
        let clone = sandbox.clone_of(&first, "clone", &[]);
        clone.git(&["remote", "add", "second", text(&last.dir)]);
        clone.register(&["fetch", "origin"]).ok();
        clone.register(&["fetch", "second"]).ok();
        std::fs::rename(&first.dir, sandbox.path("away")).unwrap();
        let args = ["check", "--policy", "transcripts", "HEAD", "--json"];
        clone.ask(&args).status(2);
        clone.register(&[&args[..], &["--fetch"]].concat()).ok();
        clone.ask(&args).ok();
    });
}

// REQ-FORGE-003. A locally missing branch of a diverged session is identified on its own.
#[test]
fn transcripts_reports_only_the_missing_snapshot() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        agent_link(&repo, &repo.head(), ONE);
        capture(sandbox, &repo, ONE, "Start one");
        let missing = repo.store().snapshot(ONE).id;
        capture(sandbox, &repo, ONE, "Start two");
        let store = repo.store();
        let id = e2e::session_id(ONE);
        let name = format!("refs/register/sessions/{}/{id}", &id[..2]);
        let mut files = store.files(&store.refs()[&name]);
        files.retain(|path, _| !path.contains(&missing));
        let snapshots = store.snapshots(ONE);
        let kept = snapshots.iter().find(|s| s.id != missing).unwrap();
        store.write_session(ONE, &files, kept.manifest.at("ended").number());
        let run = repo.ask(&["check", "--policy", "transcripts", "HEAD", "--json"]);
        let document = shaped("check", run.status(2));
        let gaps = document.at("policies.0.notChecked");
        assert_eq!(gaps.items().len(), 1);
        assert!(has_item(gaps, "not here", &[("snapshot", &missing)]));
    });
}

// REQ-FORGE-003, REQ-INST-005. A pipeline reads a verdict even when its reader has gone.
#[test]
fn verdicts_and_errors_keep_their_status_without_a_reader() {
    let sandbox = Sandbox::new();
    let repo = quiet(&sandbox, "code");
    let secret = Transcript::new("my-agent", "two")
        .prompt(&["DB_PASS", "WORD=abcdefghij"].concat())
        .save(&sandbox.path("secret.jsonl"));
    agent_link(&repo, &repo.head(), ONE);
    let unsigned = published(&repo, None, None);
    repo.store().git(&[
        "update-ref",
        "refs/register/remotes/origin/ledger",
        &unsigned,
    ]);
    for (args, status) in [
        (&["verify", "--require-signed"][..], 1),
        (&["redact", "--check", &secret], 1),
        (&["show", "no-such-revision"], 2),
        (&["log", "no-such-revision"], 2),
        (&["sessions"], 0),
        (&["doctor"], 1),
    ] {
        let dir = if args == ["doctor"] {
            sandbox.path("home")
        } else {
            repo.dir.clone()
        };
        for form in [&[][..], &["--json"]] {
            let args = [args, form].concat();
            repo.env.register(&dir, &args).status(status);
            let command = repo.env.register_command(&dir, &args);
            Started::with_closed_stdout(command).wait().status(status);
        }
    }
}

// REQ-FORGE-003. One revision names its history and the walk continues past the first thousand commits.
#[test]
fn git_register_checks_the_whole_history_of_a_revision() {
    let sandbox = Sandbox::new();
    let repo = quiet(&sandbox, "code");
    let marked = repo.commit_raw(&[], &naming("Named", &[ONE]));
    agent_link(&repo, &marked, TWO);
    let mut input = String::new();
    for n in 0..1_001 {
        input.push_str(&format!(
            "commit refs/heads/main\ncommitter Ada <ada@example.com> {} +0000\ndata 2\nx\n",
            1_766_500_000 + n,
        ));
        if n == 0 {
            input.push_str(&format!("from {marked}\n"));
        }
        input.push('\n');
    }
    repo.env
        .git_at(
            &repo.dir,
            1_766_500_000,
            &["fast-import", "--quiet"],
            input.as_bytes(),
        )
        .ok();
    let args = ["check", "--policy", "linked", "HEAD", "--json"];
    let run = repo.git_register(&args);
    let document = shaped("check", run.status(1));
    assert_eq!(document.at("range.commits").number(), 1_004);
    assert_eq!(document.at("policies.0.failures.0.commit").text(), marked);
    repo.git_register(&["check", "--policy", "linked", "HEAD^!"])
        .ok();
    let wrong = repo.git_register(&["check", "--policy", "unknown", "HEAD"]);
    wrong
        .status(2)
        .says("linked")
        .says("transcripts")
        .says("signed");
}

// REQ-FORGE-003, REQ-LINEAGE-003. A candidate alone asks for nothing.
#[test]
fn unmarked_candidate_does_not_need_a_link() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let change = [("a.txt", "one\n")];
        e2e::reading::branch(&repo, "topic");
        let origin = repo.commit_raw(&change, b"Original\n");
        agent_link(&repo, &origin, ONE);
        e2e::reading::branch(&repo, "copy");
        let copy = repo.commit_raw(&change, b"Retold\n");
        assert!(
            repo.resolve(&[&copy])
                .remove(0)
                .contains(&format!("candidate {origin} {ONE}"))
        );
        let run = repo.ask(&["check", "--policy", "linked", "--fetch", "HEAD^!", "--json"]);
        assert_eq!(run.ok().json().at("policies.0.checked").number(), 0);
    });
}

// REQ-FORGE-003. A warning about the queue does not take the place of the closing verdict.
#[test]
fn check_closes_with_its_verdict_after_a_warning() {
    let sandbox = Sandbox::new();
    let repo = quiet(&sandbox, "code");
    agent_link(&repo, &repo.head(), ONE);
    repo.record(&[e2e::reading::tombstone(ONE, None)]);
    e2e::reading::leave_the_queue_unread(&repo);
    let args = ["check", "--policy", "transcripts", "HEAD", "--json"];
    let run = repo.register(&args);
    let document = shaped("check", run.status(1));
    assert!(e2e::reading::flag(&document, "queueNotRead"));
    let err = run.err();
    assert!(err.lines().last().unwrap().contains("violated"), "{err}");
}
