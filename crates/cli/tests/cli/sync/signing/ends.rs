//! Which commits are signed, with which key, and what a signature costs those who want none (REQ-LEDGER-004).

use super::*;

/// How many commands of Git a machine ran that have this word.
fn count_of(machine: &Disturbed, word: &str) -> usize {
    let is_one = |line: &&String| line.split(' ').any(|one| one == word);
    machine.git.iter().filter(is_one).count()
}

/// The names of the objects of a repository.
fn objects(repository: &str) -> String {
    let all = [
        "cat-file",
        "--batch-all-objects",
        "--batch-check=%(objectname)",
    ];
    git(repository, &all)
}

// REQ-LEDGER-004: signed as the commits of the user are, and otherwise the commit that would have gone without a key. The code
// repository gets no object, and nothing stays of the directory.
#[test]
fn the_published_ledger_is_signed_as_the_commits_of_the_user_are() {
    for git_program in gits() {
        for format in ["sha1", "sha256"] {
            let two = Two::of(format, git_program.clone());
            let signer = Signer::of(&two.a);
            for one in [&two.a, &two.b] {
                one.ok(&["share", "origin", "all"]);
            }
            for (session, prompt) in [("codex:1", "one"), ("codex:2", "two")] {
                two.a.did(session, prompt, 1, "HEAD");
                let before = objects(&two.a.code);
                let one = two.sync(&two.a, &[], 0);
                assert_eq!(ends(&one).1, "done");
                assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 1));
                assert_eq!(objects(&two.a.code), before);
                assert!(no_directory(&two.a));
                assert_eq!((two.a.kept(), two.a.error()), (two.refs(), None));
            }
            let published = two.published();
            assert_eq!((published.len(), signer.asked().len()), (2, 2));
            for commit in &published {
                two.is_signed_well(&signer, commit);
                let shows = ["show", "-s", "--format=%an <%ae>, %cn <%ce>, %s", commit];
                let who = "gitregister <gitregister@localhost>";
                assert_eq!(git(&two.remote, &shows), format!("{who}, {who}, publish\n"));
            }
            // Those of the transcripts are not.
            let session = two.session_on_remote("codex:1").unwrap();
            assert!(!git(&two.remote, &["cat-file", "commit", &session]).contains("gpgsig"));
            two.remote_is_whole();
            // Nothing is new, so the key is not asked, and neither for a look at what would go.
            two.sync(&two.a, &[], 0);
            two.a.did("codex:3", "three", 1, "HEAD");
            two.sync(&two.a, &["--dry-run"], 0);
            assert_eq!(signer.asked().len(), 2);
            // The other clone takes it, and signs nothing itself. It asks for no transcript that it did not capture.
            two.sync(&two.b, &[], 0);
            assert_eq!(two.b.kept(), two.refs()[..1]);
        }
    }
}

// REQ-LEDGER-004: the setting of the register wins over that of the user, in both directions. Who signs nothing starts no command
// for it: whether to sign is in the one read of the configuration that each look at the consent has.
#[test]
fn the_setting_of_the_register_wins_and_no_signature_costs_nothing() {
    for git_program in gits() {
        let run = |register: Option<&str>, of_user: Option<&str>| {
            let (two, signer) = Two::signing("ledger", &git_program);
            signer.unset("commit.gpgsign");
            for (name, value) in [("register.sign", register), ("commit.gpgsign", of_user)] {
                value.iter().for_each(|value| signer.set(name, value));
            }
            two.a.did("codex:1", "one", 1, "HEAD");
            let mut machine = two.machine(&two.a);
            two.sync_on(&mut machine, &[], 0);
            let head = &two.published()[0];
            let is_signed = git(&two.remote, &["cat-file", "commit", head]).contains("gpgsig");
            assert_eq!(signer.asked().len(), usize::from(is_signed));
            let for_it = ["commit-tree", "pack-objects", "hash-object"];
            for word in for_it {
                assert_eq!(count_of(&machine, word), usize::from(is_signed), "{word}");
            }
            let is_read = |line: &&String| line.contains("register\\..*");
            // One to choose the remote, one before the look and one before the push.
            assert_eq!(
                machine.git.iter().filter(is_read).count(),
                3,
                "{:#?}",
                machine.git
            );
            (is_signed, machine.git.len())
        };
        let (is_signed, count) = run(None, None);
        assert!(!is_signed);
        for (register, of_user) in [(Some("false"), Some("true")), (None, Some("off"))] {
            assert_eq!(run(register, of_user), (false, count));
        }
        for (register, of_user) in [(Some("true"), None), (Some("yes"), Some("false"))] {
            assert!(run(register, of_user).0);
        }
    }
}

// REQ-LEDGER-004: a value that is neither true nor false is never taken for "no", whatever the run is to do. The key is not asked,
// and nothing is remembered about the remote, because it is the configuration of this clone.
#[test]
fn a_setting_that_cannot_be_read_publishes_nothing() {
    let (two, signer) = Two::signing("all", &gits()[0]);
    let is_closed = |name: &str, more: &[&str]| {
        let before = two.refs();
        let one = two.sync(&two.a, more, 2);
        assert_eq!(text(&one, "published"), "not signed", "{more:?}");
        assert!(text(&one, "error").contains(name), "{one:?}");
        assert!(!text(&one, "error").contains("perhaps"), "{one:?}");
        assert_eq!((sent(&one), transcripts(&one)), ([0; 4], vec![]));
        assert_eq!((two.refs(), two.a.error()), (before, None), "{more:?}");
    };
    // Git takes an empty value for "no", so this one goes without a signature.
    signer.set("commit.gpgsign", "");
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    for name in ["register.sign", "commit.gpgSign"] {
        signer.set(name, "perhaps");
        // With nothing to send, and then with something.
        is_closed(name, &[]);
        two.a.did(&format!("codex:{name}"), "two", 1, "HEAD");
        is_closed(name, &[]);
        is_closed(name, &["--dry-run"]);
        // That of the user counts only without one of the register.
        if name == "register.sign" {
            signer.unset(name);
        }
    }
    super::super::history::mirror(&two);
    is_closed("commit.gpgSign", &["--restore"]);
    is_closed("commit.gpgSign", &["--restore", "--dry-run"]);
    assert_eq!(signer.asked().len(), 0);
}

// REQ-LEDGER-004, REQ-SYNC-005: `--restore` puts back the commit that was accepted last. When commits are to be signed and that one is
// not, it says so, before and after; of a signed one it says nothing, and neither of one that need not be signed.
#[test]
fn a_restored_commit_without_a_signature_is_said() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        let restored = |more: &[&str]| {
            super::super::history::mirror(&two);
            let ran = two.run(&two.a, &[&["sync", "origin", "--restore"], more].concat());
            assert_eq!(ran.status, 0, "{}", ran.err);
            ran
        };
        let is_said = |is_so: bool| {
            for more in [&["--dry-run"][..], &[]] {
                let ran = restored(more);
                let said = ran.err.lines().filter(|line| {
                    line.starts_with("gitregister: origin: ") && line.contains("has no signature")
                });
                assert_eq!(said.count(), usize::from(is_so), "{more:?}: {}", ran.err);
                let one = about(&restored(&[more, &["--json"]].concat()), "origin");
                let marked = one.get("isRestoredUnsigned");
                assert_eq!(marked, is_so.then_some(&Json::Bool(true)), "{more:?}");
            }
        };
        signer.set("commit.gpgsign", "false");
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        is_said(false);
        signer.set("commit.gpgsign", "true");
        is_said(true);
        assert_eq!(signer.asked().len(), 0);
        two.a.did("codex:2", "two", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        is_said(false);
        assert_eq!(signer.asked().len(), 1);
    }
}

// REQ-LEDGER-004, REQ-SYNC-004: what a person reads when the key says no: the reason in one line with what to do, and the words of
// the program. The other remotes go on.
#[test]
fn a_failure_is_said_and_the_other_remotes_go_on() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        let other = two.a.dir.at("other.git");
        git("/", &["init", "-q", "--bare", &other]);
        git(&two.a.code, &["remote", "add", "other", &other]);
        two.a
            .ok(&["share", "other", "ledger", "--commits", "origin"]);
        two.a.did("codex:1", "one", 1, "HEAD");
        let mut machine = two.machine(&two.a);
        let ran = signer.run_beside(&mut machine, &["sync"], |number| match number {
            1 => Says::No,
            _ => Says::Yes,
        });
        assert_eq!((ran.status, signer.asked().len()), (2, 2));
        assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
        assert!(
            ran.err
                .contains("origin: its ledger commit has to be signed and was not")
        );
        assert!(
            ran.err.contains("run 'gitregister sync origin' again"),
            "{}",
            ran.err
        );
        assert_eq!(ran.out.matches("the key said no").count(), 1, "{}", ran.out);
        assert_eq!((two.refs(), two.a.error()), (vec![], Some("unsigned")));
        assert_eq!(refs(&other, "refs/").len(), 1);
        let bytes = fs::read(two.a.error_path()).unwrap();
        assert!(
            String::from_utf8(bytes)
                .unwrap()
                .contains("the key said no")
        );
    }
}

// REQ-LEDGER-004: the key is the one that Git takes for the commits of this user, though the commit is of gitregister. With OpenPGP
// Git would look for one of the committer, so it is told the name of the user. With SSH it finds the key itself.
#[test]
fn git_is_asked_for_the_key_of_the_user() {
    let asked_for = |set: &dyn Fn(&Signer)| {
        let (two, signer) = Two::signing("ledger", &gits()[0]);
        for (name, value) in [("user.name", "A"), ("user.email", "a@example.com")] {
            git(&two.a.code, &["config", name, value]);
        }
        set(&signer);
        two.a.did("codex:1", "one", 1, "HEAD");
        let mut machine = two.machine(&two.a);
        let _ = run_on(&["sync", "origin"], &mut machine);
        let commands = machine.git.iter();
        let commands: Vec<&String> = commands
            .filter(|line| line.contains(" commit-tree "))
            .collect();
        let [command] = commands[..] else {
            panic!("{commands:?}")
        };
        let (_, from) = command.split_once(" commit-tree ").unwrap();
        from.rsplit_once(' ').unwrap().0.to_string()
    };
    let own = asked_for(&|_| {});
    assert!(
        own.starts_with("-S/") && own.ends_with("/signer/key"),
        "{own}"
    );
    assert_eq!(asked_for(&|signer| signer.unset("user.signingkey")), "-S");
    let open_pgp = |signer: &Signer| {
        signer.unset("gpg.format");
        signer.set("gpg.program", "false");
    };
    assert_eq!(
        asked_for(&|signer| {
            open_pgp(signer);
            signer.unset("user.signingkey");
        }),
        "-SA <a@example.com>"
    );
    assert_eq!(
        asked_for(&|signer| {
            open_pgp(signer);
            signer.set("user.signingkey", "0xABCD");
        }),
        "-S0xABCD"
    );
}

// REQ-LEDGER-004: the name of a user can be somewhere else than in the configuration, such as in the environment. Then Git signs the
// user's commits, and this one it cannot sign. What is said leads on from there.
#[test]
fn a_key_that_only_the_users_commits_find_is_to_be_named() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    signer.unset("gpg.format");
    signer.unset("user.signingkey");
    let program = signer.at("gpg");
    crate::support::put_program(
        &program,
        "#!/bin/sh\necho \"gpg: skipped: No secret key\" >&2; exit 2\n",
        0o755,
    );
    signer.set("gpg.program", &program);
    two.a.did("codex:1", "one", 1, "HEAD");
    let ran = two.run(&two.a, &["sync", "origin", "--json"]);
    assert_eq!(ran.status, 2, "{}", ran.out);
    let one = about(&ran, "origin");
    assert_eq!(ends(&one), as_ends("no ledger", "not signed"));
    let error = text(&one, "error");
    assert!(error.contains("git commit-tree -S") && error.contains("set user.signingkey"));
}

// REQ-LEDGER-004: only what a `sync` of a person publishes is signed. The commits of a capture, a link, a merge and a drain are not,
// and no hook and no drain asks for a key.
#[test]
fn nothing_else_is_ever_signed() {
    for git_program in gits() {
        let (two, signer) = Two::signing("ledger", &git_program);
        two.b.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.b, &[], 0);
        two.a.did("codex:2", "two", 1, "HEAD");
        does(&two, &two.a, &["private", "codex:2"]);
        does(&two, &two.a, &["fetch", "origin"]);
        does(&two, &two.a, &["drain"]);
        does(&two, &two.a, &["repair"]);
        // The ledgers of both are merged, and there is nothing to send.
        assert_eq!(
            text(&two.sync(&two.a, &[], 0), "published"),
            "nothing to send"
        );
        assert_eq!(signer.asked(), [""; 0]);
        let everything = git(two.a.store(), &["log", "--all", "--format=%H%x09%s%x09%G?"]);
        assert!(everything.lines().count() > 3, "{everything}");
        assert!(
            everything.lines().all(|line| line.ends_with("\tN")),
            "{everything}"
        );
    }
}
