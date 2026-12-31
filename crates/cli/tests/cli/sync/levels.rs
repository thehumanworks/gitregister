//! What goes at each level, and what is held back until the user or a push of the commits says otherwise.

use std::os::unix::fs::PermissionsExt;

use super::*;

/// Words that are in the transcripts of these tests, and in nothing that the program says or notes.
const MARKER: &str = "marmalade-hippo";

// REQ-SYNC-001: without a consent nothing is sent, and that is no failure. What others shared is taken all the same.
#[test]
fn without_a_consent_nothing_is_sent() {
    let two = Two::new(gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(ends(&one), as_ends("no ledger", "not shared"));
    assert_eq!((sent(&one), two.refs()), ([0; 4], Vec::new()));
    assert_eq!(text(&one, "level"), "none");
    let all = two.run(&two.a, &["sync"]);
    assert_eq!((all.status, all.err.as_str()), (0, ""));
    assert!(
        all.out.contains("'gitregister share <remote>'"),
        "{}",
        all.out
    );
    let empty = two.run(&two.a, &["sync", "--json"]);
    assert_eq!(
        empty.out,
        "{\"isDryRun\":false,\"remotes\":[],\"purgingHere\":0}\n"
    );
}

// REQ-SYNC-001: a consent is for the URLs that it was given for.
#[test]
fn a_remote_that_moved_gets_nothing_until_the_user_agrees_again() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    let other = two.a.dir.at("other.git");
    git("/", &["clone", "-q", "--bare", &two.remote, &other]);
    git(&two.a.code, &["remote", "set-url", "origin", &other]);
    let one = two.sync(&two.a, &[], 2);
    assert_eq!(ends(&one), as_ends("no ledger", "share again"));
    assert_eq!(list(&one, "changed"), [Json::String("urls".to_string())]);
    assert!(text(&one, "error").contains("'gitregister share origin'"));
    assert!(two.refs().is_empty() && refs(&other, "refs/register/").is_empty());
    // That is known here and changes with the next command, so nothing is remembered about the remote.
    assert_eq!(two.a.error(), None);
    two.a.ok(&["share", "origin", "all"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(ends(&one), as_ends("no ledger", "done"));
    assert_eq!(refs(&other, "refs/register/").len(), 2);
}

// REQ-SYNC-001: a level that somebody wrote into the configuration by hand, or that a newer version knows, is no consent.
#[test]
fn a_level_without_a_consent_sends_nothing() {
    let two = Two::new(gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    for level in ["all", "everything"] {
        git(&two.a.code, &["config", "register.origin.share", level]);
        // It counts as a remote to go to also without its name.
        let ran = two.run(&two.a, &["sync", "--json"]);
        assert_eq!(ran.status, 2);
        let one = about(&ran, "origin");
        assert_eq!(text(&one, "published"), "share again");
        assert_eq!(list(&one, "changed"), [Json::String("level".to_string())]);
        assert_eq!((text(&one, "level"), two.refs()), ("none".into(), vec![]));
    }
    // A lower level than the one that was agreed to holds at once, and a higher one does not.
    two.a.ok(&["share", "origin", "ledger"]);
    git(&two.a.code, &["config", "register.origin.share", "all"]);
    let one = two.sync(&two.a, &[], 2);
    assert_eq!(
        (text(&one, "published"), text(&one, "level")),
        ("share again".to_string(), "ledger".to_string())
    );
    git(&two.a.code, &["config", "register.origin.share", "none"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(text(&one, "published"), "not shared");
    assert!(two.refs().is_empty());
}

// REQ-SYNC-002, REQ-SYNC-003, REQ-PRIV-001: with the level `ledger` another clone sees which session made a commit, and no
// text of a person is on the remote. A link waits for its commit.
#[test]
fn the_ledger_goes_after_the_commits() {
    for git_program in gits() {
        for format in ["sha1", "sha256"] {
            let two = Two::of(format, git_program.clone());
            for one in [&two.a, &two.b] {
                one.ok(&["share", "origin", "ledger"]);
            }
            two.a.did("codex:1", MARKER, 1, "HEAD");
            two.a.committed("local");
            two.a.did("codex:2", MARKER, 1, "HEAD");
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(ends(&one), as_ends("no ledger", "done"));
            assert_eq!((sent(&one), transcripts(&one)), ([1, 1, 0, 0], vec![]));
            assert_eq!(held(&one), ["record unpublished", "session unpublished"]);
            assert_eq!(two.refs().len(), 1, "{:?}", two.refs());
            assert_eq!(two.records_on_remote().len(), 2);
            // What was pushed is what this clone knows of the remote, and nothing arrives of it later.
            assert_eq!(two.a.kept(), two.refs());

            let one = two.sync(&two.b, &[], 0);
            assert_eq!(ends(&one), as_ends("merged", "nothing to send"));
            assert!(two.b.ok(&["show", "HEAD"]).contains("codex:1"));

            git(&two.a.code, &["push", "-q", "origin", "main"]);
            let one = two.sync(&two.a, &[], 0);
            assert_eq!(ends(&one), as_ends("unchanged", "done"));
            assert_eq!((sent(&one), held(&one)), ([1, 1, 0, 0], vec![]));
            two.sync(&two.b, &[], 0);
            assert_eq!(ledger_of(&two.a), ledger_of(&two.b));
        }
    }
}

// REQ-SYNC-002, REQ-SYNC-003: with the level `all` the transcript goes too, after its entry, and the clone that sent it knows
// the ref.
#[test]
fn a_transcript_goes_after_its_entry() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        two.a.did("codex:1", MARKER, 1, "HEAD");
        let mut machine = two.machine(&two.a);
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!(
            (sent(&one), transcripts(&one)),
            ([1, 1, 0, 0], vec!["codex:1".into()])
        );
        let pushes: Vec<&String> = machine
            .git
            .iter()
            .filter(|line| line.contains(" push "))
            .collect();
        assert_eq!(pushes.len(), 2, "{pushes:#?}");
        assert!(pushes[0].contains(LEDGER_REF) && pushes[1].contains("refs/register/sessions/"));
        assert_eq!((two.refs().len(), two.a.kept()), (2, two.refs()));
        let own = git(two.a.store(), &["rev-parse", &session_name("codex:1")]);
        // The format fixes the commit, so the two are one.
        assert_eq!(two.session_on_remote("codex:1").unwrap(), own.trim());

        // The other clone adds a state of its own to the same session, and takes nothing away.
        two.sync(&two.b, &[], 0);
        two.b.did("codex:1", MARKER, 2, "HEAD");
        let one = two.sync(&two.b, &[], 0);
        assert_eq!(transcripts(&one), ["codex:1"]);
        assert_eq!(two.b.kept(), two.refs());
    }
}

// REQ-PRIV-004, REQ-SYNC-002: a later state of a session stays here while the session has commits that are not published.
#[test]
fn pending_work_keeps_the_newer_state_here() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let before = two.refs();
    two.a.committed("local");
    two.a.did("codex:1", MARKER, 2, "HEAD");
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(held(&one), ["record unpublished", "session pending work"]);
    let count = list(&one, "held")
        .iter()
        .map(|one| number(one, "count"))
        .collect::<Vec<_>>();
    assert_eq!(count, [1, 1]);
    assert_eq!(two.refs(), before);
    two.a.ok(&["allow", "codex:1"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!((sent(&one), transcripts(&one).len()), ([0, 1, 0, 0], 1));
    assert_eq!(held(&one), ["record unpublished"]);
    // The older state is no longer current, so the ref has the newer one alone.
    assert_eq!(two.snapshots_on_remote("codex:1").len(), 1);
    git(&two.a.code, &["push", "-q", "origin", "main"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!((sent(&one), held(&one)), ([1, 0, 0, 0], vec![]));
}

// REQ-PRIV-004, REQ-PRIV-005: what the user keeps private stays, and so does a session that worked elsewhere too.
#[test]
fn a_private_session_and_one_of_mixed_scope_stay_here() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    two.a.ok(&["private", "codex:1"]);
    let elsewhere = transcript("codex:2", MARKER, 1)
        + "{\"kind\":\"tool\",\"tool\":{\"name\":\"Edit\",\"args\":{\"path\":\"/elsewhere/a\"}},\"files\":[\"/elsewhere/a\"]}\n";
    two.a.imported(&elsewhere);
    two.a.ok(&["link", "HEAD", "codex:2"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(text(&one, "published"), "nothing to send");
    let expected = [
        "record private",
        "record mixed scope",
        "session private",
        "session mixed scope",
    ];
    let mut found = held(&one);
    found.sort();
    let mut expected = expected.map(str::to_string).to_vec();
    expected.sort();
    assert_eq!((found, two.refs()), (expected, vec![]));
    let dry = two.run(&two.a, &["sync", "--dry-run", "origin"]);
    assert_eq!(dry.status, 0, "{}", dry.err);
    let preview = dry.out;
    assert!(
        preview.contains("'gitregister allow <session>' permits sharing on a later sync"),
        "{preview}"
    );
    two.a.ok(&["allow", "codex:2"]);
    let one = two.sync(&two.a, &[], 0);
    assert_eq!(transcripts(&one), ["codex:2"]);
    assert!(two.records_on_remote().len() == 2 && two.refs().len() == 2);
}

// REQ-PRIV-004: the user set something for the session, and what it was cannot be read. It can have been `private`.
#[test]
fn a_state_that_cannot_be_read_keeps_the_session_here() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    two.a.ok(&["allow", "codex:1"]);
    let id = key("codex:1").id().as_str().to_string();
    let path = format!("{}/state/sharing/{id}", two.a.register());
    let allowed = fs::read(&path).unwrap();
    let elsewhere = two.a.dir.at("elsewhere");
    fs::write(&elsewhere, &allowed).unwrap();
    let kept = |why: &str| {
        let one = two.sync(&two.a, &[], 0);
        assert_eq!(held(&one), ["record private", "session private"], "{why}");
        assert!(two.refs().is_empty(), "{why}");
        fs::remove_file(&path).unwrap();
    };
    fs::write(&path, "x").unwrap();
    kept("damaged");
    let newer = String::from_utf8(allowed.clone()).unwrap();
    assert!(newer.contains("\"v\":1"));
    fs::write(&path, newer.replacen("\"v\":1", "\"v\":2", 1)).unwrap();
    kept("newer");
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    kept("a link");
    // More than is read of such a file, whatever the rights of the user are.
    fs::write(&path, [&allowed[..], &[b' '; 1024 * 1024]].concat()).unwrap();
    kept("too large");
    fs::write(&path, &allowed).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    // The administrator of a machine can open it still.
    match fs::read(&path) {
        Err(_) => kept("not to be opened"),
        Ok(_) => fs::remove_file(&path).unwrap(),
    }
    fs::write(&path, allowed).unwrap();
    two.sync(&two.a, &[], 0);
    assert_eq!(two.refs().len(), 2);
}

// REQ-NFR-008, REQ-PRIV-001: the text form says what went, what is held back and what to do about it, and nothing that a
// person wrote.
#[test]
fn the_text_says_what_went_and_what_stayed() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    two.a.committed("local");
    two.a.did("codex:2", MARKER, 1, "HEAD");
    let dry = two.run(&two.a, &["sync", "--dry-run"]);
    assert_eq!((dry.status, dry.err.as_str()), (0, ""));
    let ran = two.run(&two.a, &["sync"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let commit = two.refs()[0].1[..10].to_string();
    let expected = format!(
        "origin  no ledger  ({commit})\n  at: {}\n  sharing: done (level all)\n  sent: 1 link, 1 session record\n  sent: 1 transcript, {} bytes, 0 redactions\n  held back, unpublished: 1 record, 1 session (its commits are not on a branch or tag of the remote yet; push them, then sync again)\n",
        two.remote,
        two.a.worked_here("codex:1", MARKER, 1).len()
    );
    assert_eq!(ran.out, expected);
    let again = two.run(&two.a, &["sync"]);
    assert!(
        again
            .out
            .starts_with(&format!("origin  unchanged  ({commit})\n"))
    );
    assert!(
        again.out.contains("sharing: nothing to send"),
        "{}",
        again.out
    );
    for line in [
        "  sharing: not sent (level all)",
        "  would send: 1 link",
        "    codex:1  ",
        "    codex:2  1 commit",
    ] {
        assert!(dry.out.contains(line), "{line}: {}", dry.out);
    }
    for text in [&dry.out, &ran.out, &again.out] {
        assert!(!text.contains(MARKER), "{text}");
    }
    let state = everything(&format!("{}/state", two.a.register()));
    let is_free = |bytes: &Vec<u8>| !String::from_utf8_lossy(bytes).contains(MARKER);
    assert!(state.values().all(is_free));
}

// REQ-PRIV-004: what the user set for the sessions cannot be looked at, so nobody knows what is private.
#[test]
fn states_that_cannot_be_listed_send_nothing() {
    let two = Two::sharing("all", gits()[0].clone());
    two.a.did("codex:1", MARKER, 1, "HEAD");
    two.a.ok(&["private", "codex:1"]);
    for is_too_long in [false, true] {
        let mut machine = two.machine(&two.a);
        machine.unlisted = Some(("/state/sharing", is_too_long));
        let one = two.sync_on(&mut machine, &[], 2);
        assert_eq!(text(&one, "published"), "not tried");
        assert_eq!((sent(&one), two.refs()), ([0; 4], vec![]));
    }
}

// REQ-SYNC-001: `share` writes no setting that has its value already. The file of the configuration can be another program's too, and
// one that was not changed is not touched.
#[test]
fn a_setting_that_is_there_is_not_written_again() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let path = format!("{}/.git/config", two.a.code);
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let touched = |arguments: &[&str]| {
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(two.run(&two.a, arguments).status, 0);
        let is_new = fs::metadata(&path).unwrap().modified().unwrap() != old;
        assert_eq!(fs::read(&path).unwrap() != before, is_new, "{arguments:?}");
        is_new
    };
    // The URL is another one, so the user agrees again.
    let other = two.a.dir.at("other.git");
    git("/", &["clone", "-q", "--bare", &two.remote, &other]);
    git(&two.a.code, &["remote", "set-url", "origin", &other]);
    assert!(!touched(&["share", "origin"]));
    assert!(!touched(&["sync", "origin"]));
    // One of the two has another value.
    assert!(touched(&["share", "origin", "all"]));
    assert!(touched(&["share", "origin", "none"]));
    assert!(!touched(&["share", "origin", "none"]));
    // A value from another file is not one of this repository: whoever changes that file did not agree to anything.
    let shared = two.a.dir.at("shared");
    fs::write(&shared, "[register \"origin\"]\n\tshare = ledger\n").unwrap();
    git(&two.a.code, &["config", "--unset", "register.origin.share"]);
    git(&two.a.code, &["config", "include.path", &shared]);
    assert!(touched(&["share", "origin", "ledger"]));
    let own = [
        "config",
        "--local",
        "--no-includes",
        "--get-all",
        "register.origin.share",
    ];
    assert_eq!(git(&two.a.code, &own), "ledger\n");
}
